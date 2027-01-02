//! New films and photos: from the computer of who prepares onto that of the wall.

use crate::shows::at;
use crate::{Page, words};
use gloo_net::http::Request;
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local;
use web_sys::{Event, File, HtmlInputElement};

/// In bytes. A part that takes longer than the minute after which the server gives a film up would never
/// come, also not again: so this is for a phone with 0.3 Mb/s.
const PART: f64 = 2.0 * 1024.0 * 1024.0;

/// What this page has not sent yet: the name of each file, and why it will not come.
#[derive(Clone, Copy)]
pub struct Waiting(RwSignal<Vec<(String, Option<&'static str>)>>);

impl Waiting {
    pub fn new() -> Waiting {
        Waiting(RwSignal::new(Vec::new()))
    }

    /// Sends one after the other, also while somebody looks at something else on the page.
    fn send(self, files: Vec<File>) {
        self.0.update(|all| {
            all.retain(|(_, trouble)| trouble.is_none());
            all.extend(files.iter().map(|file| (file.name(), None)));
        });
        spawn_local(async move {
            for file in files {
                let name = file.name();
                let sent = self.send_one(&file).await;
                self.0.update(|all| match sent {
                    Ok(()) => all.retain(|(one, _)| *one != name),
                    Err(why) => {
                        let mut all = all.iter_mut();
                        if let Some(one) = all.find(|(one, _)| *one == name) {
                            one.1 = Some(why);
                        }
                    }
                });
            }
        });
    }

    async fn send_one(self, file: &File) -> Result<(), &'static str> {
        let (name, of) = (file.name(), file.size());
        if of == 0.0 {
            return Err("súbor je prázdny");
        }
        let mut from = 0.0;
        while from < of {
            let to = of.min(from + PART);
            let part = file.slice_with_f64_and_f64(from, to);
            let part = part.map_err(|_| "súbor sa nedá prečítať")?;
            let place = js_sys::encode_uri_component(&name);
            let address = at(&format!("/api/v1/media/{place}/{from}/{of}"));
            // The network of a phone is sometimes away for a while.
            let mut pause = 1000;
            loop {
                let request = Request::put(&address).body(part.clone());
                let request = request.map_err(|_| "súbor sa nedá prečítať")?;
                match request.send().await.map(|answer| answer.status()) {
                    Ok(200..300) => break,
                    Ok(400) => return Err("taký názov súboru sa nedá použiť, premenuj ho"),
                    Ok(409) => return Err("nahrávanie sa prerušilo, skús to znova"),
                    Ok(_) if pause > 16_000 => {
                        return Err("nedá sa to uložiť na disk počítača so stenou, asi je plný");
                    }
                    Err(_) if pause > 16_000 => return Err("program steny neodpovedá"),
                    _ => TimeoutFuture::new(pause).await,
                }
                pause *= 2;
            }
            from = to;
        }
        Ok(())
    }
}

/// Where a file is chosen, and how it comes.
#[component]
pub fn Bring(name: &'static str, words: &'static str) -> impl IntoView {
    let page = expect_context::<Page>();
    let choose = move |event: Event| {
        let input: HtmlInputElement = event_target(&event);
        let files = input.files();
        let files = files.iter().flat_map(|files| {
            let all = 0..files.length();
            all.filter_map(|number| files.get(number))
        });
        page.waiting.send(files.collect());
        // So that the same file can be chosen again.
        input.set_value("");
    };
    let arriving = page.of(|state| Some(state.arriving.clone()));
    let lines = move || {
        let arriving = arriving.get().unwrap_or_default();
        let is_told = |name: &str| arriving.iter().any(|one| one.file == name);
        let mut waiting = page.waiting.0.get();
        waiting.retain(|(name, trouble)| trouble.is_some() || !is_told(name));
        let waiting = waiting.into_iter().map(|(name, trouble)| {
            let words = trouble.unwrap_or("čaká na nahratie").to_owned();
            (name, words, trouble.is_some())
        });
        let arriving = arriving.iter().map(|one| {
            let words = words::arriving(one);
            (one.file.clone(), words, one.trouble.is_some())
        });
        let line = |(name, words, is_bad): (String, String, bool)| {
            view! { <li class:bad=is_bad><b>{name}</b>" "{words}</li> }
        };
        arriving.chain(waiting).map(line).collect_view()
    };
    view! {
        <label class="bring">
            <input
                type="file"
                multiple
                accept="video/*,image/jpeg,image/png"
                aria-label=name
                on:change=choose
            />
            {words}
        </label>
        <ul class="arriving">{lines}</ul>
    }
}

#[component]
pub fn NewFilm() -> impl IntoView {
    view! {
        <section class="part" aria-label="Pridať film">
            <h2>"Pridať film"</h2>
            <Bring
                name="Pridať film alebo obrázok"
                words="Presuň sem video alebo obrázok, alebo klikni a vyber ho"
            />
            <p class="hint">"Prerobí sa sám a potom je v ponuke filmov."</p>
        </section>
    }
}
