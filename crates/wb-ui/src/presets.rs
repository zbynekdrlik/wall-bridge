//! The preset editor (#40), after `docs/mockups/presets-v1.html`. What an edit does is decided
//! in `wb_core::preset_edit`; this file draws the draft and talks to `/api/presets`.

use gloo_net::http::{Request, Response};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::time::Duration;
use wb_core::numbers::SHOW_MS;
use wb_core::preset::{Mode, Preset, PresetFile, Source};
use wb_core::preset_edit::{
    error_text, rate_text, DisplayInfo, Draft, Inventory, SenderInfo, Side,
};

const COLORS: [&str; 6] = [
    "#0969da", "#bf3989", "#1a7f37", "#bc4c00", "#8250df", "#57606a",
];
const EDIT_HEADER: &str = "X-WallBridge-Edit";

/// How long the page shows that something was done.
const DONE_FOR: Duration = Duration::from_secs(4);

/// The line in the bottom bar.
#[derive(Clone, PartialEq)]
enum Message {
    Nothing,
    /// Goes by itself after [`DONE_FOR`].
    Done(String),
    /// Stays until its outcome is known.
    Busy(String),
    /// Stays until the next action.
    Error(String),
}

#[derive(Clone, Copy)]
struct Page {
    file: RwSignal<Option<PresetFile>>,
    inv: RwSignal<Inventory>,
    /// Index of the edited preset; the length of the list = a new one, not saved yet.
    current: RwSignal<usize>,
    draft: RwSignal<Option<Draft>>,
    msg: RwSignal<Message>,
    /// Counts the messages, so the timer of an old one leaves a newer one alone.
    msg_no: RwSignal<u64>,
    asking: RwSignal<bool>,
}

async fn read<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, String> {
    let r = Request::get(url).send().await.map_err(|e| e.to_string())?;
    body(r).await
}

async fn body<T: serde::de::DeserializeOwned>(r: Response) -> Result<T, String> {
    accepted(r).await?.json().await.map_err(|e| e.to_string())
}

/// The answer, or in words why the engine refused.
async fn accepted(r: Response) -> Result<Response, String> {
    if !r.ok() {
        let text = r.text().await.unwrap_or_default();
        // 409 is the engine's own sentence: why it did not do it.
        return Err(match r.status() {
            409 => text,
            code => format!("{code} {text}"),
        });
    }
    Ok(r)
}

/// The list of presets with the draft in its place.
pub fn with_draft(file: &PresetFile, current: usize, draft: &Preset) -> PresetFile {
    let mut f = file.clone();
    match f.presets.get_mut(current) {
        Some(p) => {
            // The active preset keeps being the active one under its new name.
            if p.name == f.active {
                f.active = draft.name.clone();
            }
            *p = draft.clone();
        }
        None => f.presets.push(draft.clone()),
    }
    f
}

/// The size of a sender's picture: as it is now, else as far as its slices reach.
pub fn sender_size(name: &str, inv: &Inventory, pictures: &[Source]) -> (u32, u32) {
    if let Some(s) = inv.senders.iter().find(|s| s.name == name) {
        return (s.width, s.height);
    }
    pictures
        .iter()
        .filter(|p| p.sender == name)
        .filter_map(|p| p.crop)
        .fold((0, 0), |(w, h), c| {
            (w.max(c.x + c.width), h.max(c.y + c.height))
        })
}

/// The offered mode of this size with the rate nearest to `hz_milli`.
pub fn mode_of_size(modes: &[Mode], width: u32, height: u32, hz_milli: u32) -> Option<Mode> {
    modes
        .iter()
        .filter(|m| (m.width, m.height) == (width, height))
        .min_by_key(|m| m.hz_milli.abs_diff(hz_milli))
        .copied()
}

impl Page {
    fn say(self, m: Message) {
        let no = self.msg_no.get_untracked() + 1;
        self.msg_no.set(no);
        let fades = matches!(m, Message::Done(_));
        self.msg.set(m);
        if fades {
            set_timeout(
                move || {
                    if self.msg_no.get_untracked() == no {
                        self.msg.set(Message::Nothing);
                    }
                },
                DONE_FOR,
            );
        }
    }

    fn done(self, text: impl Into<String>) {
        self.say(Message::Done(text.into()));
    }

    fn error(self, text: impl Into<String>) {
        self.say(Message::Error(text.into()));
    }

    /// The user does something else: an error has been read, and an open confirmation was for
    /// what was there before.
    fn acted(&self) {
        self.asking.set(false);
        if matches!(self.msg.get_untracked(), Message::Error(_)) {
            self.msg.set(Message::Nothing);
        }
    }

    fn open(&self, i: usize) {
        self.current.set(i);
        let draft = self
            .file
            .with_untracked(|f| f.as_ref().and_then(|f| f.presets.get(i).cloned()))
            .map(|p| self.inv.with_untracked(|inv| Draft::open(&p, inv)));
        self.draft.set(draft);
    }

    fn open_active(&self) {
        let i = self.file.with_untracked(|f| {
            f.as_ref()
                .and_then(|f| f.presets.iter().position(|p| p.name == f.active))
        });
        self.open(i.unwrap_or(0));
    }

    fn load(self) {
        spawn_local(async move {
            let got = match read::<Inventory>("/api/inventory").await {
                Ok(inv) => read::<PresetFile>("/api/presets").await.map(|f| (inv, f)),
                Err(e) => Err(e),
            };
            match got {
                Ok((inv, file)) => {
                    self.inv.set(inv);
                    self.file.set(Some(file));
                    self.open_active();
                }
                Err(e) => self.error(format!("Presety sa nenačítali: {e}")),
            }
        });
    }

    /// A new preset from `p`, not saved yet.
    fn add(&self, p: Preset) {
        self.acted();
        let end = self
            .file
            .with_untracked(|f| f.as_ref().map_or(0, |f| f.presets.len()));
        self.current.set(end);
        self.draft
            .set(Some(self.inv.with_untracked(|inv| Draft::open(&p, inv))));
    }

    fn edit(&self, f: impl FnOnce(&mut Draft)) {
        self.acted();
        self.draft.update(|d| {
            if let Some(d) = d {
                f(d)
            }
        });
    }

    /// Saves the draft; with `activate` it also goes to the outputs.
    fn save(self, activate: bool) {
        self.acted();
        let (Some(file), Some(draft)) = (self.file.get_untracked(), self.draft.get_untracked())
        else {
            return;
        };
        let (current, preset) = (self.current.get_untracked(), draft.preset());
        let next = with_draft(&file, current, &preset);
        if let Err(e) = next.validate() {
            self.error(error_text(&e));
            return;
        }
        if next.active != file.active {
            self.error("Zapnutý preset sa nedá premenovať. Duplikuj ho.");
            return;
        }
        spawn_local(async move {
            if !self.put(next.presets).await {
                return;
            }
            self.current.set(current);
            if !activate {
                self.done("Uložené. Výstupy sa nezmenili.");
                return;
            }
            // Answered once the outputs run, or the previous preset is back.
            self.say(Message::Busy("Preset sa zapína…".into()));
            let sent = Request::post("/api/presets/activate")
                .header(EDIT_HEADER, "1")
                .json(&serde_json::json!({ "name": preset.name }));
            match call(sent).await {
                Ok(f) => {
                    self.file.set(Some(f));
                    self.done("Preset je zapnutý.");
                }
                Err(e) => self.error(format!("Preset sa nezapol: {e}")),
            }
        });
    }

    /// Every running output shows the number of its card; the engine ends it by itself.
    fn show_numbers(self) {
        self.acted();
        let cards: Vec<String> = self.draft.with_untracked(|d| {
            let outputs = d.iter().flat_map(|d| &d.outputs);
            outputs.map(|o| o.monitor.clone()).collect()
        });
        spawn_local(async move {
            let asked = Request::post("/api/outputs/numbers")
                .header(EDIT_HEADER, "1")
                .json(&serde_json::json!({ "monitors": cards }));
            match send(asked).await {
                Ok(_) => self.done(format!(
                    "Čísla sa na {} sekúnd ukážu na zapnutých výstupoch.",
                    SHOW_MS / 1000
                )),
                Err(e) => self.error(format!("Čísla sa neukázali: {e}")),
            }
        });
    }

    async fn put(&self, presets: Vec<Preset>) -> bool {
        let sent = Request::put("/api/presets")
            .header(EDIT_HEADER, "1")
            .json(&serde_json::json!({ "presets": presets }));
        match call(sent).await {
            Ok(f) => {
                self.file.set(Some(f));
                true
            }
            Err(e) => {
                self.error(format!("Neuložené: {e}"));
                false
            }
        }
    }

    /// Deletes the edited preset (a new one is only forgotten).
    fn delete(self) {
        self.acted();
        let Some(mut file) = self.file.get_untracked() else {
            return;
        };
        let i = self.current.get_untracked();
        if i >= file.presets.len() {
            self.open_active();
            return;
        }
        file.presets.remove(i);
        spawn_local(async move {
            if self.put(file.presets).await {
                self.open_active();
                self.done("Preset je zmazaný.");
            }
        });
    }
}

async fn call(sent: Result<Request, gloo_net::Error>) -> Result<PresetFile, String> {
    body(send(sent).await?).await
}

async fn send(sent: Result<Request, gloo_net::Error>) -> Result<Response, String> {
    let r = sent
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    accepted(r).await
}

/// The sender's picture with its slices; `only` draws one of them.
fn picture(d: &Draft, inv: &Inventory, sender: &str, only: Option<usize>) -> AnyView {
    let (w, h) = sender_size(sender, inv, &d.pictures);
    let mine: Vec<(usize, &Source)> = d
        .pictures
        .iter()
        .enumerate()
        .filter(|(_, p)| p.sender == sender)
        .collect();
    let many = mine.len() > 1;
    let boxes = mine
        .iter()
        .enumerate()
        .filter(|(_, (i, _))| only.is_none_or(|o| o == *i))
        .map(|(n, (i, p))| {
            let (x, y, cw, ch) = p
                .crop
                .map_or((0, 0, w, h), |c| (c.x, c.y, c.width, c.height));
            let text = if many {
                (n + 1).to_string()
            } else {
                "celý".into()
            };
            view! {
                <rect x=x y=y width=cw height=ch fill=COLORS[i % COLORS.len()] fill-opacity=".8"
                    stroke="Canvas" stroke-width=w / 200/>
                <text x=x + cw / 2 y=y + ch / 2 font-size=(ch / 4).min(cw / 7)>{text}</text>
            }
        })
        .collect_view();
    view! {
        <svg class="pic" viewBox=format!("0 0 {} {}", w.max(1), h.max(1)) role="img"
            aria-label=sender.to_string()>{boxes}</svg>
    }
    .into_any()
}

fn sender_card(page: Page, d: &Draft, inv: &Inventory, s: SenderInfo, live: bool) -> AnyView {
    let mine: Vec<usize> = (0..d.pictures.len())
        .filter(|&i| d.pictures[i].sender == s.name)
        .collect();
    let used = !mine.is_empty();
    let button = |text: &'static str, cols: u32, rows: u32| {
        let s = s.clone();
        view! { <button on:click=move |_| page.edit(|d| d.cut(&s, cols, rows))>{text}</button> }
    };
    let buttons = if used {
        let name = s.name.clone();
        view! {
            {button("Celý", 1, 1)} {button("2 × 2", 2, 2)} {button("4 vedľa seba", 4, 1)}
            <button on:click=move |_| page.edit(|d| d.remove(&name))>"Nepoužiť"</button>
        }
        .into_any()
    } else {
        button("Použiť", 1, 1).into_any()
    };
    let numbers = mine
        .iter()
        .enumerate()
        .filter_map(|(n, &i)| d.pictures[i].crop.map(|c| (n, i, c)))
        .map(|(n, i, c)| {
            let (w, h) = (s.width, s.height);
            let field = move |side: Side, label: &'static str, value: u32| {
                view! {
                    <input type="number" min="0" aria-label=format!("Výrez {}: {label}", n + 1)
                        prop:value=value.to_string()
                        on:change=move |e| {
                            let v = event_target_value(&e).parse().unwrap_or(0);
                            page.edit(|d| d.set_side(i, side, v, w, h));
                        }/>
                }
            };
            view! {
                <div class="nums">
                    <span><i class="dot" style:background=COLORS[i % COLORS.len()]></i> {n + 1}</span>
                    {field(Side::X, "X", c.x)} {field(Side::Y, "Y", c.y)}
                    {field(Side::Width, "Šírka", c.width)} {field(Side::Height, "Výška", c.height)}
                </div>
            }
        })
        .collect_view();
    let cut = mine.iter().any(|&i| d.pictures[i].crop.is_some());
    view! {
        <div class="card sender" class:off=!used class:wide=cut>
            <strong>{s.name.clone()}</strong>
            <div class="hint">{format!("{} × {}", s.width, s.height)}</div>
            {(!live).then(|| view! { <div class="warn">"Resolume tento Spout teraz neposiela."</div> })}
            {used.then(|| picture(d, inv, &s.name, None))}
            <div class="row">{buttons}</div>
            {cut.then(|| view! {
                <div class="nums head"><span></span><b>"X"</b><b>"Y"</b><b>"Šírka"</b><b>"Výška"</b></div>
            })}
            {numbers}
        </div>
    }
    .into_any()
}

fn output_card(page: Page, d: &Draft, inv: &Inventory, i: usize) -> AnyView {
    let o = &d.outputs[i];
    let display = inv
        .displays
        .iter()
        .find(|x| x.monitor.contains(&o.monitor) || o.monitor.contains(&x.monitor));
    let (title, name) = match display.map(DisplayInfo::title) {
        Some((title, name)) => (format!("{} · {title}", i + 1), name),
        None if d.surround => ("Spojený široký obraz (Surround)".into(), None),
        None => (format!("{} · {}", i + 1, o.monitor), None),
    };
    let joined = inv.joined.as_ref().filter(|_| d.surround);
    let pictures = (0..d.pictures.len())
        .map(|p| {
            let label = d.picture_label(p);
            view! { <option value=p.to_string() selected=o.picture == Some(p)>{label}</option> }
        })
        .collect_view();
    // A mode that is set but not offered now stays in the list, so opening changes nothing.
    let mut modes = display.map(|x| x.modes.clone()).unwrap_or_default();
    if let Some(m) = o.mode.filter(|m| !modes.contains(m)) {
        modes.insert(0, m);
    }
    let mut sizes: Vec<(u32, u32)> = vec![];
    for m in &modes {
        if !sizes.contains(&(m.width, m.height)) {
            sizes.push((m.width, m.height));
        }
    }
    let now = o.mode;
    let size_options = sizes
        .iter()
        .map(|&(w, h)| {
            let on = now.is_some_and(|m| (m.width, m.height) == (w, h));
            view! { <option value=format!("{w}x{h}") selected=on>{format!("{w} × {h}")}</option> }
        })
        .collect_view();
    let rate_options = modes
        .iter()
        .filter(|m| now.is_some_and(|n| (n.width, n.height) == (m.width, m.height)))
        .map(|m| {
            let on = now == Some(*m);
            view! { <option value=m.hz_milli.to_string() selected=on>{rate_text(m.hz_milli)}</option> }
        })
        .collect_view();
    let modes_of_size = modes.clone();
    let shown = o
        .picture
        .map(|p| picture(d, inv, &d.pictures[p].sender, Some(p)));
    view! {
        <div class="card output" class:off=o.picture.is_none()>
            <strong>{title}</strong>
            {name.map(|n| view! { <div class="hint">{n}</div> })}
            {joined.map(|j| view! { <div class="hint">{j.text()}</div> })}
            {(!o.connected).then(|| view! { <div class="warn">"Displej nie je pripojený."</div> })}
            {shown}
            {d.surround.then(|| view! {
                <div class="hint">"Obraz prechádza plynulo cez všetky displeje. Displeje musia mať rovnaké rozlíšenie a frekvenciu."</div>
            })}
            {(d.surround && o.picture.is_none()).then(|| view! { <div class="warn">"Vyber obraz z Resolume."</div> })}
            <label>"Obraz"
                <select on:change=move |e| {
                    let v = event_target_value(&e).parse().ok();
                    page.edit(|d| d.outputs[i].picture = v);
                }>
                    <option value="" selected=o.picture.is_none()>"nič (čierna)"</option>
                    {pictures}
                </select>
            </label>
            <label>"Rozlíšenie"
                <select disabled=d.surround on:change=move |e| {
                    let v = event_target_value(&e);
                    let size = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                    let Some((w, h)) = size else { return };
                    let hz = now.map_or(60_000, |m| m.hz_milli);
                    let mode = mode_of_size(&modes_of_size, w, h, hz);
                    page.edit(|d| d.outputs[i].mode = mode);
                }>{size_options}</select>
            </label>
            <label>"Frekvencia"
                <select disabled=d.surround on:change=move |e| {
                    let Ok(hz_milli) = event_target_value(&e).parse() else { return };
                    page.edit(|d| if let Some(m) = &mut d.outputs[i].mode { m.hz_milli = hz_milli });
                }>{rate_options}</select>
            </label>
            {d.size_note(i, inv).map(|t| view! { <div class="warn">{t}</div> })}
        </div>
    }
    .into_any()
}

fn preset_buttons(page: Page) -> impl IntoView {
    move || {
        let file = page.file.get()?;
        let current = page.current.get();
        let mut names: Vec<(usize, String, bool)> = file
            .presets
            .iter()
            .enumerate()
            .map(|(i, p)| (i, p.name.clone(), p.name == file.active))
            .collect();
        if current >= names.len() {
            names.push((current, "neuložený preset".into(), false));
        }
        let live = names.get(current).is_some_and(|n| n.2);
        Some(view! {
            {names.into_iter().map(|(i, name, on)| view! {
                <button class="preset" aria-pressed=(i == current).to_string()
                    on:click=move |_| if i != page.current.get_untracked() { { page.acted(); page.open(i) } }>
                    {name} {on.then(|| view! { <span class="on">" ● beží"</span> })}
                </button>
            }).collect_view()}
            <button on:click=move |_| page.add(Preset {
                name: "Nový preset".into(), surround: false, outputs: vec![],
            })>"+ Nový"</button>
            <button on:click=move |_| {
                if let Some(d) = page.draft.get_untracked() {
                    let mut p = d.preset();
                    p.name += " (kópia)";
                    page.add(p);
                }
            }>"Duplikovať"</button>
            <button disabled=live on:click=move |_| page.delete()>"Zmazať"</button>
        })
    }
}

/// The preset section of the dashboard.
#[component]
pub fn Presets() -> impl IntoView {
    let page = Page {
        file: RwSignal::new(None),
        inv: RwSignal::new(Inventory::default()),
        current: RwSignal::new(0),
        draft: RwSignal::new(None),
        msg: RwSignal::new(Message::Nothing),
        msg_no: RwSignal::new(0),
        asking: RwSignal::new(false),
    };
    page.load();
    let name = move || {
        page.draft
            .with(|d| d.as_ref().map(|d| d.name.clone()).unwrap_or_default())
    };
    let senders = move || {
        let (d, inv) = (page.draft.get()?, page.inv.get());
        // Senders that are there, used ones first, then used ones that are gone.
        let used = |n: &str| d.pictures.iter().any(|p| p.sender == n);
        let mut all: Vec<(SenderInfo, bool)> =
            inv.senders.iter().map(|s| (s.clone(), true)).collect();
        for p in &d.pictures {
            if !all.iter().any(|(s, _)| s.name == p.sender) {
                let (width, height) = sender_size(&p.sender, &inv, &d.pictures);
                let name = p.sender.clone();
                all.push((
                    SenderInfo {
                        name,
                        width,
                        height,
                    },
                    false,
                ));
            }
        }
        all.sort_by_key(|(s, _)| !used(&s.name));
        Some(
            all.into_iter()
                .map(|(s, live)| sender_card(page, &d, &inv, s, live))
                .collect_view(),
        )
    };
    let outputs = move || {
        let (d, inv) = (page.draft.get()?, page.inv.get());
        Some(
            (0..d.outputs.len())
                .map(|i| output_card(page, &d, &inv, i))
                .collect_view(),
        )
    };
    let no_outputs = move || {
        page.draft
            .with(|d| d.as_ref().is_some_and(|d| d.outputs.is_empty()))
    };
    view! {
        <section id="presets">
            <h2>"Presety"</h2>
            <div class="row" id="preset-list">{preset_buttons(page)}</div>
            <label class="name">"Názov presetu"
                <input id="preset-name" prop:value=name on:change=move |e| {
                    let v = event_target_value(&e);
                    page.edit(|d| d.name = v);
                }/>
            </label>
            <h2>"1. Obraz z Resolume"</h2>
            <p class="hint">"Spouty, ktoré Resolume práve posiela. Každý sa dá použiť celý alebo rozrezať na výrezy."</p>
            <div class="grid" id="senders">{senders}</div>
            <h2>"2. Výstupy karty NVIDIA"</h2>
            <p class="hint">"Ku každému výstupu vyber obraz, rozlíšenie a frekvenciu. V ponuke je len to, čo pripojený displej podporuje."</p>
            <div class="row">
                <button id="ident" on:click=move |_| page.show_numbers()>"Ukázať čísla na výstupoch"</button>
                <label class="chk"><input type="checkbox" id="join"
                    prop:checked=move || page.draft.with(|d| d.as_ref().is_some_and(|d| d.surround))
                    disabled=move || page.inv.with(|i| i.surround.is_none())
                    on:change=move |e| {
                        let on = event_target_checked(&e);
                        let inv = page.inv.get_untracked();
                        page.edit(|d| d.set_surround(on, &inv));
                    }/>
                    " Spojiť výstupy do jedného širokého obrazu (Surround)"
                </label>
            </div>
            <div class="grid" id="outputs">{outputs}</div>
            {move || no_outputs().then(|| view! { <p class="warn">"Karta teraz nevidí žiadny displej."</p> })}
            <div class="bar">
                <span id="preset-msg" role="status" class:warn=move || matches!(page.msg.get(), Message::Error(_))>
                    {move || match page.msg.get() {
                        Message::Nothing => String::new(),
                        Message::Done(t) | Message::Busy(t) | Message::Error(t) => t,
                    }}
                </span>
                <button id="preset-save" on:click=move |_| page.save(false)>"Uložiť"</button>
                {move || if page.asking.get() {
                    view! {
                        <span id="preset-question">{move || format!("Zapnúť „{}“? Výstupy na pár sekúnd zhasnú.", name().trim())}</span>
                        <button on:click=move |_| page.asking.set(false)>"Zrušiť"</button>
                        <button class="main" id="preset-confirm" on:click=move |_| {
                            page.save(true);
                        }>"Naozaj zapnúť"</button>
                    }.into_any()
                } else {
                    view! {
                        <button class="main" id="preset-activate" on:click=move |_| { page.acted(); page.asking.set(true) }>"Uložiť a zapnúť"</button>
                    }.into_any()
                }}
            </div>
        </section>
    }
}
