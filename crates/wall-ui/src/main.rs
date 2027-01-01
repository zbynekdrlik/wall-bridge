//! The page of the wall. In the preparation nothing touches the wall; live, every scene is a button.

mod bring;
mod draft;
mod field;
mod live;
mod prepare;
mod words;

use bring::Waiting;
use draft::{Drafts, Letters, Spot};
use gloo_timers::callback::Interval;
use leptos::prelude::*;
use live::Live;
use prepare::Prepare;
use wall_api::{Code, Command, Named, State, Wall};
use wall_core::Day;
use wstack_look::page::{How, Message, Said, look};
use wstack_state::page::{Notice, Page as Start, Remote};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// In milliseconds.
const MINUTE: u32 = 60_000;

/// What every part of the page needs.
#[derive(Clone, Copy)]
pub struct Page {
    pub remote: Remote<Wall>,
    pub choices: Drafts<Spot>,
    pub styles: Drafts<Letters>,
    pub waiting: Waiting,
    pub is_live: RwSignal<bool>,
    /// That is prepared for.
    pub day: RwSignal<Day>,
    /// The scene that somebody prepares, when they have chosen one.
    pub chosen: RwSignal<Option<String>>,
}

impl Page {
    /// Something of the state; nothing before it has come.
    pub fn of<T>(
        self,
        what: impl Fn(&State) -> Option<T> + Send + Sync + 'static,
    ) -> Memo<Option<T>>
    where
        T: PartialEq + Send + Sync + 'static,
    {
        Memo::new(move |_| (self.remote.state).with(|state| what(state.as_deref()?)))
    }

    /// The day that the pictures of the scenes are for.
    fn day_of(self, state: &State, scene: &str) -> Day {
        if !self.is_live.get() {
            return self.day.get();
        }
        // What is on the wall stays what it is, and the others come as they would be started.
        match &state.on {
            Some(on) if on.scene == scene => on.day,
            _ => state.days.next(today()),
        }
    }
}

pub fn named<'a>(state: &'a State, key: &str) -> Option<&'a Named> {
    state.scenes.iter().find(|one| one.key == key)
}

pub fn today() -> Day {
    let now = js_sys::Date::new_0();
    let (month, day) = (now.get_month() + 1, now.get_date());
    let text = format!("{:04}-{month:02}-{day:02}", now.get_full_year());
    text.parse().expect("the browser's day is a day")
}

fn words(notice: Notice<'_, Wall>) -> String {
    let words = match notice {
        Notice::Warned(never) => match *never {},
        Notice::Refused(error) => match error.code {
            // The page says it with what it was, and offers it again.
            Code::Changed => "",
            Code::NotFound => "To už na stene nie je, niekto to medzitým zmenil",
            Code::NotSaved => "Nedá sa to uložiť, disk počítača so stenou odmieta zápis",
            Code::Off => "Stena je vypnutá, najprv ju zapni",
            Code::Unavailable => "Program steny neodpovedá, skús to znova",
            _ => "Nepodarilo sa to",
        },
    };
    words.into()
}

/// A picture of the wall with the edges of its screens.
#[component]
pub fn Picture(
    #[prop(into)] name: Signal<String>,
    #[prop(into)] address: Signal<String>,
) -> impl IntoView {
    view! {
        <span class="wall">
            <img src=address alt=name />
        </span>
    }
}

/// How a scene will be, or is.
pub fn still(page: Page, key: String) -> Signal<String> {
    let address = page.of(move |state| {
        let named = named(state, &key)?;
        let day = page.day_of(state, &key);
        let scene = js_sys::encode_uri_component(&key);
        let mark = words::mark(state, day, named);
        Some(format!("/api/v1/still/{day}/{scene}?v={mark}"))
    });
    Signal::derive(move || address.get().unwrap_or_default())
}

/// All scenes as buttons. `beside` says what stands beside the name, and whether it warns.
#[component]
pub fn Scenes(
    press: impl Fn(String) + Copy + Send + Sync + 'static,
    is_current: impl Fn(&str) -> bool + Copy + Send + Sync + 'static,
    beside: impl Fn(&State, &Named) -> (&'static str, bool) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let page = expect_context::<Page>();
    let keys = page.of(|state| {
        Some(
            state
                .scenes
                .iter()
                .map(|one| one.key.clone())
                .collect::<Vec<_>>(),
        )
    });
    let card = move |key: String| {
        let of = StoredValue::new(key.clone());
        let shown = page.of(move |state| {
            let named = of.with_value(|key| named(state, key).cloned())?;
            Some((named.scene.name.clone(), beside(state, &named)))
        });
        let name = Memo::new(move |_| shown.get().unwrap_or_default().0);
        let beside = Memo::new(move |_| shown.get().unwrap_or_default().1);
        let is_on = page.of(move |state| {
            Some(of.with_value(|key| state.on.as_ref().is_some_and(|on| on.scene == *key)))
        });
        view! {
            <button
                type="button"
                class="scene"
                class:live=move || page.is_live.get() && is_on.get() == Some(true)
                aria-current=move || of.with_value(|key| is_current(key)).to_string()
                on:click=move |_| press(of.get_value())
            >
                // The name stands under it.
                <Picture name=Signal::stored(String::new()) address=still(page, key) />
                <span>
                    <span>{name}</span>
                    <i class:old=move || beside.get().1>{move || beside.get().0}</i>
                </span>
            </button>
        }
    };
    view! {
        <div class="scenes">
            <For each=move || keys.get().unwrap_or_default() key=String::clone children=card />
        </div>
    }
}

#[component]
fn Troubles() -> impl IntoView {
    let page = expect_context::<Page>();
    let troubles = page.of(|state| Some(state.troubles.clone()));
    let troubles = move || troubles.get().filter(|troubles| !troubles.is_empty());
    move || {
        troubles().map(|troubles| {
            let lines = troubles.into_iter();
            let lines = lines.map(|one| view! { <li><b>{one.place}</b>": "{one.what}</li> });
            view! {
                <section class="part trouble" aria-label="Treba pozrieť">
                    <h2>"Treba pozrieť"</h2>
                    <ul>{lines.collect_view()}</ul>
                </section>
            }
        })
    }
}

#[component]
fn App() -> impl IntoView {
    let remote = Remote::<Wall>::start(Start {
        client: format!("page {VERSION}"),
        version: VERSION,
        status: "/api/status",
        words,
    });
    let said = RwSignal::new(None);
    let page = Page {
        remote,
        choices: Drafts::new(remote, said),
        styles: Drafts::new(remote, said),
        waiting: Waiting::new(),
        is_live: RwSignal::new(false),
        day: RwSignal::new(today().to_prepare()),
        chosen: RwSignal::new(None),
    };
    provide_context(page);
    // A page that stays open until the next week would prepare for the service that is over.
    let mut known = today();
    let next_week = move || {
        let now = today();
        if now != known && page.day.get_untracked() < now {
            page.day.set(now.to_prepare());
        }
        known = now;
    };
    Interval::new(MINUTE, next_week).forget();
    Effect::new(move || {
        let words = remote.notice.get().filter(|words| !words.is_empty());
        if let Some(words) = words {
            said.set(Some(Said::new(How::Bad, words)));
        }
    });
    let mode = move |is_live: bool, words: &'static str| {
        view! {
            <button
                type="button"
                class:ws-live=is_live
                aria-pressed=move || (page.is_live.get() == is_live).to_string()
                on:click=move |_| page.is_live.set(is_live)
            >
                {words}
            </button>
        }
    };
    let is_off = page.of(|state| Some(state.is_off));
    let is_there = Memo::new(move |_| remote.state.with(Option::is_some));
    let server = move || {
        remote
            .server
            .get()
            .map_or(VERSION.into(), |server| server.version)
    };
    view! {
        <header>
            <h1>"wall-bridge "<small id="version">{move || format!("v{}", server())}</small></h1>
            <div class="ws-modes" role="group" aria-label="Režim">
                {mode(false, "Príprava")}
                {mode(true, "Naživo")}
            </div>
        </header>
        <Show when=move || remote.is_away.get()>
            <p class="away" role="alert">"Program steny neodpovedá, čo je tu, môže byť staré."</p>
        </Show>
        <Show when=move || is_off.get() == Some(true)>
            <p class="off" role="alert">
                "Stena je vypnutá, nič sa na ňu neposiela."
                <button
                    type="button"
                    class="ws-button"
                    on:click=move |_| remote.send(Command::Turn { on: true })
                >
                    "Zapnúť stenu"
                </button>
            </p>
        </Show>
        <Show
            when=move || is_there.get()
            fallback=|| view! { <main><p class="hint">"Načítavam…"</p></main> }
        >
            <main class:old=move || remote.is_away.get()>
                <Show when=move || page.is_live.get() fallback=|| view! { <Prepare /> }>
                    <Live />
                </Show>
            </main>
        </Show>
        <Message said />
    }
}

fn main() {
    console_error_panic_hook::set_once();
    look();
    mount_to_body(App);
}
