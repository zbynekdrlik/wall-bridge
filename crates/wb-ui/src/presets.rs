//! The preset editor (#40), after `docs/mockups/presets-v1.html`. What an edit does is decided
//! in `wb_core::preset_edit`; this file draws the draft and talks to `/api/presets`.

use gloo_net::http::{Request, Response};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::time::Duration;
use wb_core::dashboard::{preset_mark, StatusView};
use wb_core::numbers::SHOW_MS;
use wb_core::preset::{Mode, Preset, PresetFile, Source};
use wb_core::preset_edit::{
    error_text, rate_text, DisplayInfo, Draft, Inventory, SenderInfo, Side,
};
use wb_core::preset_save::{moved, with_draft, Moved, ACTIVE_CHANGED};

const COLORS: [&str; 6] = [
    "#0969da", "#bf3989", "#1a7f37", "#bc4c00", "#8250df", "#57606a",
];
pub(crate) const EDIT_HEADER: &str = "X-WallBridge-Edit";

/// How long the page shows that something was done.
const DONE_FOR: Duration = Duration::from_secs(4);

/// How often a visible page asks what is there. The engine answers without reading the card.
pub const REFRESH: Duration = Duration::from_secs(5);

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
    draft: RwSignal<Option<Draft>>,
    /// The saved form of the preset that `draft` was opened from; `None` = a new one.
    origin: RwSignal<Option<Preset>>,
    /// The draft has something that is not saved.
    edited: RwSignal<bool>,
    /// Counts the opened drafts, so a finished save knows whether its draft is still there.
    opened: RwSignal<u64>,
    /// A refresh is on its way.
    reading: RwSignal<bool>,
    /// A change of the presets is on its way.
    writing: RwSignal<bool>,
    /// Counts the answered changes: a list read before one is old.
    written: RwSignal<u64>,
    msg: RwSignal<Message>,
    /// Counts the messages, so the timer of an old one leaves a newer one alone.
    msg_no: RwSignal<u64>,
    asking: RwSignal<bool>,
}

/// Why the engine did not do it.
pub(crate) struct Refused {
    /// The page's list of presets is old.
    stale: bool,
    pub(crate) text: String,
}

impl From<gloo_net::Error> for Refused {
    fn from(e: gloo_net::Error) -> Refused {
        Refused {
            stale: false,
            text: e.to_string(),
        }
    }
}

pub(crate) async fn read<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, Refused> {
    body(Request::get(url).send().await?).await
}

async fn body<T: serde::de::DeserializeOwned>(r: Response) -> Result<T, Refused> {
    Ok(accepted(r).await?.json().await?)
}

async fn accepted(r: Response) -> Result<Response, Refused> {
    if r.ok() {
        return Ok(r);
    }
    let text = r.text().await.unwrap_or_default();
    Err(Refused {
        stale: r.status() == 412,
        // These two are the engine's own sentence.
        text: match r.status() {
            409 | 412 => text,
            code => format!("{code} {text}"),
        },
    })
}

pub(crate) fn visible() -> bool {
    document().visibility_state() == web_sys::VisibilityState::Visible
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

    fn show(&self, origin: Option<Preset>, draft: Option<Draft>) {
        self.opened.update(|n| *n += 1);
        self.edited.set(false);
        self.origin.set(origin);
        self.draft.set(draft);
    }

    /// Opens the saved preset `name`.
    fn open(&self, name: &str) {
        let p = self.saved(name);
        let draft = p
            .as_ref()
            .map(|p| self.inv.with_untracked(|inv| Draft::open(p, inv)));
        self.show(p, draft);
    }

    fn saved(&self, name: &str) -> Option<Preset> {
        self.file.with_untracked(|f| {
            let presets = f.iter().flat_map(|f| &f.presets);
            presets.into_iter().find(|p| p.name == name).cloned()
        })
    }

    fn open_active(&self) {
        let active = self
            .file
            .with_untracked(|f| f.as_ref().map(|f| f.active.clone()));
        self.open(&active.unwrap_or_default());
    }

    /// Reads what is there now. What the user edits stays.
    fn refresh(self) {
        if self.reading.get_untracked() {
            return;
        }
        self.reading.set(true);
        let written = self.written.get_untracked();
        spawn_local(async move {
            let inv = read::<Inventory>("/api/inventory").await;
            let file = read::<PresetFile>("/api/presets").await;
            self.reading.set(false);
            let first = self.file.with_untracked(Option::is_none);
            match (inv, file) {
                (Ok(inv), Ok(file)) => {
                    self.take_inventory(inv);
                    if !self.writing.get_untracked() && self.written.get_untracked() == written {
                        self.take_file(file);
                    }
                    if first {
                        self.say(Message::Nothing);
                        self.open_active();
                    }
                }
                // Later the headline says that the engine does not answer.
                (Err(e), _) | (_, Err(e)) if first => {
                    self.error(format!("Presety sa nenačítali: {}", e.text));
                }
                _ => {}
            }
        });
    }

    /// Nothing is drawn again when nothing changed: that would close a list the user has open.
    fn take_inventory(&self, inv: Inventory) {
        if self.inv.with_untracked(|i| *i == inv) {
            return;
        }
        let mut draft = self.draft.get_untracked();
        if let Some(d) = &mut draft {
            d.refresh(&inv);
        }
        self.inv.set(inv);
        self.draft.set(draft);
    }

    fn take_file(&self, file: PresetFile) {
        if self
            .file
            .with_untracked(|f| f.as_ref().is_some_and(|f| *f == file))
        {
            return;
        }
        let origin = self.origin.get_untracked();
        let now = origin.as_ref().and_then(|o| moved(&file.presets, o));
        self.file.set(Some(file));
        if self.edited.get_untracked() {
            return;
        }
        match (now, origin) {
            (Some(Moved::Changed), Some(o)) => self.open(&o.name),
            (Some(Moved::Gone), _) => self.open_active(),
            _ => {}
        }
    }

    /// A new preset from `p`, not saved yet.
    fn add(&self, p: Preset) {
        self.acted();
        let draft = self.inv.with_untracked(|inv| Draft::open(&p, inv));
        self.show(None, Some(draft));
        self.edited.set(true);
    }

    fn edit(&self, f: impl FnOnce(&mut Draft)) {
        self.acted();
        self.edited.set(true);
        self.draft.update(|d| {
            if let Some(d) = d {
                f(d)
            }
        });
    }

    /// The edited preset is not what the page opened. Says so once; then it counts as seen.
    fn conflict(&self, m: Moved) {
        let name = self
            .origin
            .with_untracked(|o| o.as_ref().map(|o| o.name.clone()));
        self.origin.set(name.and_then(|n| self.saved(&n)));
        self.error(m.text());
    }

    /// Saves the draft; with `activate` it also goes to the outputs. An edit of the active
    /// preset is saved by the engine, once it runs.
    fn save(self, activate: bool) {
        self.acted();
        let (Some(file), Some(draft)) = (self.file.get_untracked(), self.draft.get_untracked())
        else {
            return;
        };
        let (origin, preset) = (self.origin.get_untracked(), draft.preset());
        let next = match with_draft(&file.presets, origin.as_ref(), &preset) {
            Ok(presets) => PresetFile {
                active: file.active.clone(),
                presets,
            },
            Err(m) => return self.conflict(m),
        };
        let active = origin.as_ref().is_some_and(|o| o.name == file.active);
        if active && preset.name != file.active {
            self.error("Zapnutý preset sa nedá premenovať. Duplikuj ho.");
            return;
        }
        if let Err(e) = next.validate() {
            self.error(error_text(&e));
            return;
        }
        if active && !activate && origin.as_ref() != Some(&preset) {
            self.error(ACTIVE_CHANGED);
            return;
        }
        let opened = self.opened.get_untracked();
        self.writing.set(true);
        if activate {
            self.say(Message::Busy("Preset sa zapína…".into()));
        }
        spawn_local(async move {
            let base = file.presets;
            let done = if !activate {
                self.put(&base, &next.presets).await
            } else if active {
                let edit = serde_json::json!({ "preset": preset, "base": base });
                self.activate(serde_json::json!({ "name": preset.name, "edit": edit }))
                    .await
            } else {
                match self.put(&base, &next.presets).await {
                    Ok(()) => {
                        self.settle(opened, &preset);
                        // Answered once the outputs run, or the previous preset is back.
                        self.activate(serde_json::json!({ "name": preset.name }))
                            .await
                    }
                    e => e,
                }
            };
            self.writing.set(false);
            match done {
                Ok(()) => {
                    self.settle(opened, &preset);
                    self.done(if activate {
                        "Preset je zapnutý."
                    } else {
                        "Uložené. Výstupy sa nezmenili."
                    });
                }
                Err(e) if e.stale => {
                    self.error(e.text);
                    self.refresh();
                }
                Err(e) if !activate => self.error(format!("Neuložené: {}", e.text)),
                Err(e) if active => self.error(format!(
                    "Preset sa nezapol: {} Tvoja úprava ostala na stránke, nie je uložená.",
                    e.text
                )),
                Err(e) => self.error(format!("Preset sa nezapol: {}", e.text)),
            }
        });
    }

    /// `preset` is saved. Its draft may have been edited further, or another one opened.
    fn settle(&self, opened: u64, preset: &Preset) {
        if self.opened.get_untracked() != opened {
            return;
        }
        self.origin.set(Some(preset.clone()));
        let same = self
            .draft
            .with_untracked(|d| d.as_ref().is_some_and(|d| d.preset() == *preset));
        self.edited.set(!same);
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
                Err(e) => self.error(format!("Čísla sa neukázali: {}", e.text)),
            }
        });
    }

    /// Has the engine read the displays from the card, which may cost the picture a refresh.
    fn read_displays(self) {
        self.acted();
        self.say(Message::Busy("Displeje sa čítajú…".into()));
        spawn_local(async move {
            let asked = Request::post("/api/inventory/displays")
                .header(EDIT_HEADER, "1")
                .build();
            let got = async { body::<Inventory>(send(asked).await?).await };
            match got.await {
                Ok(inv) => {
                    self.take_inventory(inv);
                    self.done("Displeje sú načítané.");
                }
                Err(e) => self.error(format!("Displeje sa nenačítali: {}", e.text)),
            }
        });
    }

    async fn put(&self, base: &[Preset], presets: &[Preset]) -> Result<(), Refused> {
        let sent = Request::put("/api/presets")
            .header(EDIT_HEADER, "1")
            .json(&serde_json::json!({ "base": base, "presets": presets }));
        self.change(sent).await
    }

    async fn activate(&self, what: serde_json::Value) -> Result<(), Refused> {
        let sent = Request::post("/api/presets/activate")
            .header(EDIT_HEADER, "1")
            .json(&what);
        self.change(sent).await
    }

    async fn change(&self, sent: Result<Request, gloo_net::Error>) -> Result<(), Refused> {
        let file: PresetFile = body(send(sent).await?).await?;
        self.written.update(|n| *n += 1);
        self.file.set(Some(file));
        Ok(())
    }

    /// Deletes the edited preset (a new one is only forgotten).
    fn delete(self) {
        self.acted();
        let Some(file) = self.file.get_untracked() else {
            return;
        };
        let Some(origin) = self.origin.get_untracked() else {
            self.open_active();
            return;
        };
        if let Some(m) = moved(&file.presets, &origin) {
            return self.conflict(m);
        }
        let mut rest = file.presets.clone();
        rest.retain(|p| p.name != origin.name);
        let opened = self.opened.get_untracked();
        self.writing.set(true);
        spawn_local(async move {
            let done = self.put(&file.presets, &rest).await;
            self.writing.set(false);
            match done {
                Ok(()) => {
                    if self.opened.get_untracked() == opened {
                        self.open_active();
                    }
                    self.done("Preset je zmazaný.");
                }
                Err(e) if e.stale => {
                    self.error(e.text);
                    self.refresh();
                }
                Err(e) => self.error(format!("Nezmazané: {}", e.text)),
            }
        });
    }
}

pub(crate) async fn send(sent: Result<Request, gloo_net::Error>) -> Result<Response, Refused> {
    accepted(sent?.send().await?).await
}

/// The sender's picture with its slices; `only` draws one of them.
fn picture(d: &Draft, inv: &Inventory, sender: &str, only: Option<usize>) -> AnyView {
    let (w, h) = d.drawn_size(sender, inv);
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
                <text x=x.saturating_add(cw / 2) y=y.saturating_add(ch / 2) font-size=(ch / 4).min(cw / 7)>{text}</text>
            }
        })
        .collect_view();
    view! {
        <svg class="pic" viewBox=format!("0 0 {} {}", w.max(1), h.max(1)) role="img"
            aria-label=sender.to_string()>{boxes}</svg>
    }
    .into_any()
}

/// `live` = the sender as it is sent now.
fn sender_card(
    page: Page,
    d: &Draft,
    inv: &Inventory,
    sender: String,
    live: Option<SenderInfo>,
) -> AnyView {
    let size = inv.sender_size(&sender);
    let mine: Vec<usize> = (0..d.pictures.len())
        .filter(|&i| d.pictures[i].sender == sender)
        .collect();
    let used = !mine.is_empty();
    // Only a picture of a known size can be cut.
    let button = |text: &'static str, cols: u32, rows: u32| {
        let s = live.clone().filter(|_| size.is_some())?;
        Some(
            view! { <button on:click=move |_| page.edit(|d| d.cut(&s, cols, rows))>{text}</button> },
        )
    };
    let buttons = if used {
        let name = sender.clone();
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
            let field = move |side: Side, label: &'static str, value: u32| {
                view! {
                    <input type="number" min="0" aria-label=format!("Výrez {}: {label}", n + 1)
                        prop:value=value.to_string()
                        on:change=move |e| {
                            let v = event_target_value(&e).parse().unwrap_or(0);
                            page.edit(|d| d.set_side(i, side, v, size));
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
            <strong>{sender.clone()}</strong>
            <div class="hint">{size.map_or("veľkosť nie je známa".into(), |(w, h)| format!("{w} × {h}"))}</div>
            {live.is_none().then(|| view! { <div class="warn">"Resolume tento Spout teraz neposiela."</div> })}
            {used.then(|| picture(d, inv, &sender, None))}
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
    let display = inv.display(&o.monitor);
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
    let in_wall = d.in_wall(i, inv);
    let free = (o.used && !o.connected && !in_wall && !d.surround).then(|| d.free_displays(inv));
    let give = free.filter(|f| !f.is_empty()).map(|free| {
        let options = free
            .into_iter()
            .map(|x| {
                let (title, name) = x.title();
                let label = name.map_or(title.clone(), |n| format!("{title}, {n}"));
                view! { <option value=x.monitor.clone()>{label}</option> }
            })
            .collect_view();
        view! {
            <label>"Displej"
                <select aria-label="Displej" on:change=move |e| {
                    let to = event_target_value(&e);
                    let inv = page.inv.get_untracked();
                    page.edit(|d| d.give(i, &to, &inv));
                }>
                    <option value="" selected=true>"vyber pripojený displej"</option>
                    {options}
                </select>
            </label>
        }
    });
    let use_it = (!d.surround).then(|| {
        view! {
            <label class="chk"><input type="checkbox" prop:checked=o.used disabled=!d.can_use(i)
                on:change=move |e| {
                    let on = event_target_checked(&e);
                    page.edit(|d| d.set_used(i, on));
                }/>
                " Použiť v presete"
            </label>
        }
    });
    let modes_of_size = modes.clone();
    let shown = o
        .picture
        .map(|p| picture(d, inv, &d.pictures[p].sender, Some(p)));
    view! {
        <div class="card output" class:off=o.picture.is_none() || !o.used>
            <strong>{title}</strong>
            {name.map(|n| view! { <div class="hint">{n}</div> })}
            {joined.map(|j| view! { <div class="hint">{j.text()}</div> })}
            {in_wall.then(|| view! {
                <div class="hint">"Displej je teraz súčasťou spojenej steny. Pri zapnutí presetu sa od nej oddelí."</div>
            })}
            {(!o.connected && !in_wall).then(|| view! { <div class="warn">"Displej nie je pripojený."</div> })}
            {o.on_desktop.then(|| view! {
                <div class="warn">"Displej je teraz na pracovnej ploche Windows. Keď ho dáš do presetu a ten zapneš, z plochy zmizne."</div>
            })}
            {use_it}
            {give}
            {shown}
            {d.surround.then(|| view! {
                <div class="hint">"Obraz prechádza plynulo cez všetky displeje. Displeje musia mať rovnaké rozlíšenie a frekvenciu."</div>
            })}
            {(d.surround && o.picture.is_none()).then(|| view! { <div class="warn">"Vyber obraz z Resolume."</div> })}
            {o.used.then(|| view! {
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
            })}
            {d.size_note(i, inv).filter(|_| o.used).map(|t| view! { <div class="warn">{t}</div> })}
        </div>
    }
    .into_any()
}

type Mark = Memo<Option<(String, &'static str, &'static str)>>;

fn preset_buttons(page: Page, mark: Mark, busy: Memo<bool>) -> impl IntoView {
    move || {
        let file = page.file.get()?;
        let (origin, mark) = (page.origin.get(), mark.get());
        let is_new = origin.is_none();
        let current = origin.map(|o| o.name);
        let live = current.as_ref() == Some(&file.active);
        let names = file.presets.into_iter().map(|p| p.name);
        Some(view! {
            {names.map(|name| {
                let pressed = current.as_ref() == Some(&name);
                let on = mark.clone().filter(|m| m.0 == name);
                let open = name.clone();
                view! {
                    <button class="preset" aria-pressed=pressed.to_string()
                        on:click=move |_| if !pressed { page.acted(); page.open(&open) }>
                        {name} {on.map(|(_, class, text)| view! { <span class=class>{format!(" ● {text}")}</span> })}
                    </button>
                }
            }).collect_view()}
            {is_new.then(|| view! {
                <button class="preset" aria-pressed="true">"neuložený preset"</button>
            })}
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
            <button disabled=move || live || busy.get() on:click=move |_| page.delete()>"Zmazať"</button>
        })
    }
}

/// The preset section of the dashboard.
#[component]
pub fn Presets(status: ReadSignal<Option<StatusView>>) -> impl IntoView {
    let page = Page {
        file: RwSignal::new(None),
        inv: RwSignal::new(Inventory::default()),
        draft: RwSignal::new(None),
        origin: RwSignal::new(None),
        edited: RwSignal::new(false),
        opened: RwSignal::new(0),
        reading: RwSignal::new(false),
        writing: RwSignal::new(false),
        written: RwSignal::new(0),
        msg: RwSignal::new(Message::Nothing),
        msg_no: RwSignal::new(0),
        asking: RwSignal::new(false),
    };
    // Memos, so the status that comes every second draws nothing again.
    let mark: Mark = Memo::new(move |_| status.with(|s| s.as_ref().and_then(preset_mark)));
    let busy = Memo::new(move |_| {
        let switching = status.with(|s| s.as_ref().is_some_and(|s| s.preset.switching));
        switching || page.writing.get()
    });
    page.refresh();
    let answers = Memo::new(move |_| status.with(Option::is_some));
    Effect::new(move |before: Option<bool>| {
        let now = answers.get();
        if now && before == Some(false) {
            page.refresh();
        }
        now
    });
    set_interval(
        move || {
            if visible() {
                page.refresh();
            }
        },
        REFRESH,
    );
    let name = move || {
        page.draft
            .with(|d| d.as_ref().map(|d| d.name.clone()).unwrap_or_default())
    };
    let senders = move || {
        let (d, inv) = (page.draft.get()?, page.inv.get());
        // Senders that are there, used ones first, then used ones that are gone.
        let used = |n: &str| d.pictures.iter().any(|p| p.sender == n);
        let mut all: Vec<(String, Option<SenderInfo>)> = inv
            .senders
            .iter()
            .map(|s| (s.name.clone(), Some(s.clone())))
            .collect();
        for p in &d.pictures {
            if !all.iter().any(|(name, _)| *name == p.sender) {
                all.push((p.sender.clone(), None));
            }
        }
        all.sort_by_key(|(name, _)| !used(name));
        Some(
            all.into_iter()
                .map(|(name, live)| sender_card(page, &d, &inv, name, live))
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
    let fit = move || {
        let note = page.draft.with(|d| {
            let d = d.as_ref()?;
            page.inv.with(|inv| d.fit_note(inv))
        });
        note.map(|t| view! { <p class="warn" id="fit">{t}</p> })
    };
    let no_outputs = move || {
        page.draft
            .with(|d| d.as_ref().is_some_and(|d| d.outputs.is_empty()))
    };
    view! {
        <section id="presets">
            <h2>"Presety"</h2>
            <div class="row" id="preset-list">{preset_buttons(page, mark, busy)}</div>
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
            <div id="outputs-section">
            <p class="hint">"Nový displej sa ukáže sám do pár sekúnd. Ak chýba alebo sa zmenili jeho rozlíšenia, načítaj displeje znova; obraz na výstupoch pri tom môže raz trhnúť."</p>
            <div class="row">
                <button id="read-displays" on:click=move |_| page.read_displays()>"Načítať displeje znova"</button>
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
            </div>
            {fit}
            <div class="grid" id="outputs">{outputs}</div>
            {move || no_outputs().then(|| view! { <p class="warn">"Karta teraz nevidí žiadny displej."</p> })}
            <div class="bar">
                <span id="preset-msg" role="status" class:warn=move || matches!(page.msg.get(), Message::Error(_))>
                    {move || match page.msg.get() {
                        Message::Nothing => String::new(),
                        Message::Done(t) | Message::Busy(t) | Message::Error(t) => t,
                    }}
                </span>
                <button id="preset-save" disabled=move || busy.get() on:click=move |_| page.save(false)>"Uložiť"</button>
                {move || if page.asking.get() {
                    view! {
                        <span id="preset-question">{move || format!("Zapnúť „{}“? Výstupy na pár sekúnd zhasnú.", name().trim())}</span>
                        <button on:click=move |_| page.asking.set(false)>"Zrušiť"</button>
                        <button class="main" id="preset-confirm" disabled=move || busy.get() on:click=move |_| {
                            page.save(true);
                        }>"Naozaj zapnúť"</button>
                    }.into_any()
                } else {
                    view! {
                        <button class="main" id="preset-activate" disabled=move || busy.get() on:click=move |_| { page.acted(); page.asking.set(true) }>"Uložiť a zapnúť"</button>
                    }.into_any()
                }}
            </div>
        </section>
    }
}
