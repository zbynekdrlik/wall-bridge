//! Every output socket of the NVIDIA card and what hangs on it (#47). `wb-topology` reads the
//! card, this decides and words, `GET /api/sockets` serves [`Overview`], the page draws it.
//!
//! What was not read stays `None` and is worded "neznáme"; it is never filled in from the preset
//! or `config.toml`.

use crate::connector::{Connector, ConnectorKind};
use crate::edid::Edid;
use crate::plan::{OutputPlan, Plan};
use crate::preset::{Crop, Mode};
use crate::preset_edit::{rate_text, same_display, DisplayInfo, SeenDisplay};
use crate::status::{same_make, OutputStatus};
use serde::{Deserialize, Serialize};

/// A display id of the driver. A DisplayPort socket has two, one for each kind of signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputId {
    pub id: u32,
    /// `NV_GPU_CONNECTOR_TYPE` and the driver's location index; `None` = it did not say.
    pub connector: Option<(u32, u32)>,
}

/// A display that the card sees, or an id that gave no usable answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Display {
    pub id: u32,
    /// `false` = the driver answered this id with an error, so nobody knows whether a display
    /// is there.
    pub answered: bool,
    /// `None` = it answers, but not with a valid EDID.
    pub edid: Option<Edid>,
    /// What it is driven with now; `None` = not read.
    pub now: Option<Mode>,
}

/// One read of the card: the displays that are there, or why it did not answer.
pub type Read = Result<Vec<Display>, String>;

/// One line of JSON from `wall-bridge.exe --sockets`, the process that asks the driver for the
/// engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardLine {
    /// The first line: the card's display ids.
    Ids(Vec<OutputId>),
    Read(Read),
}

struct Socket {
    name: Option<Connector>,
    ids: Vec<u32>,
}

/// Ids with the same connector are one socket. Sockets are numbered by location within their
/// kind; an id whose connector is not known stands alone, without a name.
fn sockets(ids: &[OutputId]) -> Vec<Socket> {
    let known = |i: &OutputId| {
        let (connector, location) = i.connector?;
        let kind = ConnectorKind::from_nvapi(connector)?;
        Some((kind != ConnectorKind::Hdmi, location, connector, kind))
    };
    let mut places: Vec<_> = ids.iter().filter_map(known).collect();
    places.sort_by_key(|p| (p.0, p.1, p.2));
    places.dedup();
    let mut out: Vec<Socket> = vec![];
    for p in &places {
        let before = places.iter().take_while(|q| *q != p);
        let number = 1 + before.filter(|q| q.3 == p.3).count() as u32;
        let mine = ids.iter().filter(|i| known(i).as_ref() == Some(p));
        out.push(Socket {
            name: Some(Connector {
                kind: p.3,
                number: Some(number),
            }),
            ids: mine.map(|i| i.id).collect(),
        });
    }
    let unnamed = ids.iter().filter(|i| known(i).is_none());
    out.extend(unnamed.map(|i| Socket {
        name: None,
        ids: vec![i.id],
    }));
    out
}

/// So many reads in a row that differ from the one before are no bouncing plug.
const RESTLESS: u32 = 4;

/// Follows what hangs on the card.
pub struct SocketWatch {
    sockets: Vec<Socket>,
    /// The ids of the joined wall's panels, left to right (`[topology].ids`).
    panels: Vec<u32>,
    last: Option<Read>,
    /// Reads in a row that were not told because they differed.
    differing: u32,
    told: Option<Read>,
    /// Where each display was last seen since the start, the newest last.
    seen: Vec<(u32, Edid)>,
}

impl SocketWatch {
    pub fn new(ids: &[OutputId], panels: Vec<u32>) -> SocketWatch {
        SocketWatch {
            sockets: sockets(ids),
            panels,
            last: None,
            differing: 0,
            told: None,
            seen: vec![],
        }
    }

    /// Takes a read of the card; `true` = the overview changed. The first one counts at once.
    /// After it two must agree, because a plug event comes and goes a few times; when reads keep
    /// differing the newest one counts, so nothing old stays for good.
    pub fn look(&mut self, read: Read) -> bool {
        let steady = self.told.is_none() || self.last.as_ref() == Some(&read);
        self.last = Some(read);
        self.differing = if steady { 0 } else { self.differing + 1 };
        if !self.differing.is_multiple_of(RESTLESS) || self.told == self.last {
            return false;
        }
        self.told = self.last.clone();
        self.remember();
        true
    }

    fn displays(&self) -> Option<&[Display]> {
        self.told.as_ref()?.as_deref().ok()
    }

    fn remember(&mut self) {
        let now: Vec<(u32, Edid)> = self
            .displays()
            .unwrap_or_default()
            .iter()
            .filter_map(|d| Some((d.id, d.edid.clone()?)))
            .collect();
        // A display that is there is only where it is now.
        self.seen
            .retain(|(_, old)| !now.iter().any(|(_, e)| e.key == old.key));
        self.seen.extend(now);
    }

    fn socket_of(&self, id: u32) -> Option<usize> {
        self.sockets.iter().position(|s| s.ids.contains(&id))
    }

    /// The sockets with what the running preset makes of them. `windows` are the displays as
    /// Windows lists them.
    pub fn overview(
        &self,
        plan: &Plan,
        outputs: &[OutputStatus],
        windows: &[SeenDisplay],
    ) -> Overview {
        let Some(displays) = self.displays() else {
            return Overview::default();
        };
        let run = Run {
            plan,
            outputs,
            windows,
            panels: &self.panels,
            displays,
        };
        let all_named = self.sockets.iter().all(|s| s.name.is_some());
        let mut cards: Vec<Card> = vec![];
        for s in &self.sockets {
            let (here, silent): (Vec<_>, Vec<_>) = displays
                .iter()
                .filter(|d| s.ids.contains(&d.id))
                .partition(|d| d.answered);
            if here.is_empty() && s.name.is_some() {
                cards.push(Card {
                    unknown: !silent.is_empty(),
                    ..Card::empty(s.name)
                });
            }
            cards.extend(here.into_iter().map(|d| Card {
                display: Some(run.shown(d)),
                ..Card::empty(s.name)
            }));
        }
        for (socket, missing) in self.missing(&run) {
            let name = socket.and_then(|i| self.sockets[i].name);
            let its = |c: &&mut Card| name.is_some() && c.socket == name && c.missing.is_none();
            match cards.iter_mut().find(its) {
                Some(card) => card.missing = Some(missing),
                None => cards.push(Card {
                    missing: Some(missing),
                    ..Card::empty(None)
                }),
            }
        }
        Overview {
            answers: true,
            sockets: all_named.then_some(self.sockets.len()),
            cards,
        }
    }

    /// The displays that the running preset needs and that are not there, each with the socket
    /// where it belongs, if that is known.
    fn missing(&self, run: &Run) -> Vec<(Option<usize>, Missing)> {
        let missing = |role, display| Missing {
            preset: run.plan.name.clone(),
            display,
            role,
        };
        if run.plan.surround {
            // What else hung on the socket is no panel: those are of the joined wall's make.
            let wall = run.plan.outputs.first().map_or("", |o| &o.monitor);
            let gone = |id: &u32| !run.displays.iter().any(|d| d.id == *id);
            let panels = self.panels.iter().enumerate();
            return panels
                .filter(|(_, id)| gone(id))
                .map(|(i, id)| {
                    let last = self
                        .seen
                        .iter()
                        .rfind(|(at, e)| at == id && same_make(&e.key, wall));
                    let name = last.and_then(|(_, e)| e.name.clone());
                    (self.socket_of(*id), missing(Role::Joined(i + 1), name))
                })
                .collect();
        }
        let gone = run.plan.outputs.iter().filter(|o| run.gone(o));
        gone.map(|o| {
            let fits = |e: &Edid| same_display(&e.key, &o.monitor);
            let last: Vec<_> = self.seen.iter().filter(|(_, e)| fits(e)).collect();
            match last[..] {
                [(id, e)] => {
                    let name = e.name.clone().unwrap_or_else(|| o.monitor.clone());
                    (self.socket_of(*id), missing(Role::Output, Some(name)))
                }
                _ => (None, missing(Role::Output, Some(o.monitor.clone()))),
            }
        })
        .collect()
    }

    /// Gives the displays of the preset page the names of this list, so a socket has one name on
    /// the whole page. The number that Windows gives counts something else; it stays only when
    /// the sockets were not read.
    pub fn name_displays(&self, displays: &mut [DisplayInfo]) {
        let Some(read) = self.displays() else { return };
        if self.sockets.iter().all(|s| s.name.is_none()) {
            return;
        }
        let names: Vec<Option<Connector>> = displays
            .iter()
            .map(|i| {
                let d = only(read.iter().filter(|d| d.is(&i.monitor)))?;
                only(displays.iter().filter(|j| d.is(&j.monitor)))?;
                self.sockets[self.socket_of(d.id)?].name
            })
            .collect();
        for (d, name) in displays.iter_mut().zip(names) {
            let without_number = d.connector.map(|c| Connector { number: None, ..c });
            d.connector = name.or(without_number);
        }
    }
}

/// The only item, `None` when there are none or more.
fn only<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let first = items.next()?;
    items.next().is_none().then_some(first)
}

impl Display {
    /// Whether this is the display with this StableMonitorId, or a part of one. Displays that
    /// give the same serial number cannot be told apart.
    fn is(&self, monitor: &str) -> bool {
        self.edid
            .as_ref()
            .is_some_and(|e| same_display(&e.key, monitor))
    }
}

/// What runs now.
struct Run<'a> {
    plan: &'a Plan,
    outputs: &'a [OutputStatus],
    windows: &'a [SeenDisplay],
    panels: &'a [u32],
    displays: &'a [Display],
}

impl Run<'_> {
    /// The display of a separate output, when it is certain which one it is.
    fn display_of(&self, o: &OutputPlan) -> Option<&Display> {
        let d = only(self.displays.iter().filter(|d| d.is(&o.monitor)))?;
        only(self.plan.outputs.iter().filter(|p| d.is(&p.monitor)))?;
        Some(d)
    }

    /// The display of a separate output is not there: the card does not have it, and Windows does
    /// not list it either.
    fn gone(&self, o: &OutputPlan) -> bool {
        let listed = |w: &SeenDisplay| same_display(&w.monitor, &o.monitor);
        self.display_of(o).is_none() && !self.windows.iter().any(listed)
    }

    fn shown(&self, d: &Display) -> Shown {
        let (role, picture) = self.role(d);
        Shown {
            name: d.edid.as_ref().and_then(|e| e.name.clone()),
            now: d.now,
            best: d.edid.as_ref().and_then(|e| e.best),
            role,
            picture,
        }
    }

    fn role(&self, d: &Display) -> (Option<Role>, Option<Picture>) {
        if self.plan.surround {
            if let Some(i) = self.panels.iter().position(|id| *id == d.id) {
                let picture = self.picture(0, Some((i, self.panels.len())));
                return (Some(Role::Joined(i + 1)), picture);
            }
        } else {
            let outputs = || self.plan.outputs.iter().enumerate();
            let its = |o: &OutputPlan| self.display_of(o).is_some_and(|x| x.id == d.id);
            if let Some((i, _)) = outputs().find(|(_, o)| its(o)) {
                return (Some(Role::Output), self.picture(i, None));
            }
            if outputs().any(|(_, o)| d.is(&o.monitor)) {
                return (None, None);
            }
        }
        let mut listed = self.windows.iter().filter(|w| d.is(&w.monitor));
        let Some(first) = listed.next() else {
            return (None, None);
        };
        let role = match first.on_desktop {
            true => Role::Desktop,
            false => Role::Unused,
        };
        let sure = listed.all(|w| w.on_desktop == first.on_desktop);
        (sure.then_some(role), None)
    }

    /// What output `i` shows; `panel` = (which, of how many) displays it is spread over.
    fn picture(&self, i: usize, panel: Option<(usize, usize)>) -> Option<Picture> {
        let (o, s) = (self.plan.outputs.get(i)?, self.outputs.get(i)?);
        if !s.display.target_acquired {
            return Some(Picture::Off);
        }
        let Some(source) = &o.source else {
            return Some(Picture::Black);
        };
        let sender = source.sender.clone();
        let live = s.sender.as_ref().filter(|x| x.connected);
        // The sender is reported with the first window; before it nothing is known.
        if s.pacing.vblanks == 0 {
            return None;
        }
        let part = live.and_then(|x| {
            // Unscaled, the output shows as many pixels of the picture as it has.
            let area = match o.scale {
                true => source
                    .crop
                    .unwrap_or(from_corner(x.width, x.height))
                    .within(x.width, x.height)?,
                false => from_corner(s.display.width, s.display.height),
            };
            let part = match panel {
                Some((n, of)) => column(area, n as u32, of as u32),
                None => area,
            };
            Some((x, part.within(x.width, x.height)?))
        });
        Some(match part {
            Some((x, part)) => Picture::Part {
                sender,
                width: x.width,
                height: x.height,
                part,
            },
            None => Picture::Lost { sender },
        })
    }
}

fn from_corner(width: u32, height: u32) -> Crop {
    Crop {
        x: 0,
        y: 0,
        width,
        height,
    }
}

/// Column `n` of `of` equally wide ones.
fn column(area: Crop, n: u32, of: u32) -> Crop {
    let width = area.width / of;
    Crop {
        x: area.x + n * width,
        width,
        ..area
    }
}

/// What a display is used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// A panel of the joined wall; its place from the left, from 1.
    Joined(usize),
    /// An output of the running preset.
    Output,
    /// On the Windows desktop.
    Desktop,
    Unused,
}

impl Role {
    fn text(&self) -> String {
        match self {
            Role::Joined(n) => format!("spojená stena, {n}. zľava"),
            Role::Output => "výstup presetu".into(),
            Role::Desktop => "plocha Windows".into(),
            Role::Unused => "nepoužitý".into(),
        }
    }
}

/// What the engine shows on a display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Picture {
    /// This part of the sender's picture, which is `width` × `height`.
    Part {
        sender: String,
        width: u32,
        height: u32,
        part: Crop,
    },
    /// The sender gives no picture now.
    Lost { sender: String },
    /// The preset wants it black.
    Black,
    /// The engine does not have the display.
    Off,
}

/// A display on a card of the overview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    pub name: Option<String>,
    /// What it is driven with now.
    pub now: Option<Mode>,
    /// Its preferred size at the highest rate it lists for it.
    pub best: Option<Mode>,
    pub role: Option<Role>,
    /// `None` = nothing from the engine, or not known (yet).
    pub picture: Option<Picture>,
}

const UNKNOWN: &str = "neznáme";

impl Shown {
    pub fn title(&self) -> String {
        self.name.clone().unwrap_or("Neznámy displej".into())
    }

    /// (label, value)
    pub fn rows(&self) -> [(&'static str, String); 4] {
        let mode = |m: &Option<Mode>| m.as_ref().map_or(UNKNOWN.into(), mode_text);
        let picture = match (&self.picture, &self.role) {
            (Some(Picture::Part { sender, .. }), _) => sender.clone(),
            (Some(Picture::Lost { sender }), _) => format!("{sender}: obraz neprichádza"),
            (Some(Picture::Black), _) => "čierna".into(),
            (Some(Picture::Off), _) => "žiadny, výstup nebeží".into(),
            (None, Some(Role::Desktop | Role::Unused)) => "nie je z wall-bridge".into(),
            (None, _) => UNKNOWN.into(),
        };
        [
            ("Ide teraz", mode(&self.now)),
            ("Zvláda najviac", mode(&self.best)),
            (
                "Použitie",
                self.role.as_ref().map_or(UNKNOWN.into(), Role::text),
            ),
            ("Obraz", picture),
        ]
    }
}

/// "2560 × 1080, 60 Hz".
fn mode_text(m: &Mode) -> String {
    format!(
        "{} × {}, {}",
        m.width,
        m.height,
        rate_text(plain_rate(m.hz_milli))
    )
}

/// The rate as people call it: a timing misses a whole number by up to 0.05 % (59.978 Hz is
/// 60 Hz). Rates of the 59.94 Hz family miss it by 0.1 % and stay.
fn plain_rate(hz_milli: u32) -> u32 {
    let whole = (hz_milli + 500) / 1000 * 1000;
    if whole.abs_diff(hz_milli) * 2000 <= whole {
        whole
    } else {
        (hz_milli + 5) / 10 * 10
    }
}

/// A display that the running preset needs and that is not there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Missing {
    pub preset: String,
    /// Its name when it was last there, else its id in the preset; a panel of the joined wall
    /// that was not seen since the start has none.
    pub display: Option<String>,
    pub role: Role,
}

/// A socket of the card. When another display hangs where one is missing, both are there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// `None` = nobody knows which one.
    pub socket: Option<Connector>,
    pub display: Option<Shown>,
    pub missing: Option<Missing>,
    /// The driver did not say whether a display is there.
    pub unknown: bool,
}

impl Card {
    fn empty(socket: Option<Connector>) -> Card {
        Card {
            socket,
            display: None,
            missing: None,
            unknown: false,
        }
    }

    pub fn title(&self) -> String {
        self.socket.map_or("Neznáma zásuvka".into(), |c| c.label())
    }

    /// (CSS class, text)
    pub fn state(&self) -> (&'static str, &'static str) {
        match (&self.missing, &self.display) {
            (Some(_), _) => ("failed", "chýba displej"),
            (None, Some(_)) => ("ok", "pripojený"),
            (None, None) if self.unknown => ("degraded", UNKNOWN),
            (None, None) => ("free", "voľný"),
        }
    }

    pub fn missing_text(&self) -> Option<String> {
        let m = self.missing.as_ref()?;
        let place = match self.socket {
            Some(_) => "tu má byť",
            None => "má byť pripojený",
        };
        let display = m.display.as_deref().unwrap_or("displej");
        let (preset, role) = (&m.preset, m.role.text());
        Some(format!("V presete {preset} {place} {display} ({role})."))
    }
}

/// `GET /api/sockets`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overview {
    /// The card was read; without that there are no cards.
    pub answers: bool,
    /// How many sockets the card has; `None` = not known, because not every one has a name.
    pub sockets: Option<usize>,
    pub cards: Vec<Card>,
}

impl Overview {
    /// The line above the cards: (CSS class, text).
    pub fn summary(&self) -> (&'static str, String) {
        if !self.answers {
            let text = "Karta NVIDIA neodpovedá, zásuvky sa nedajú zistiť.";
            return ("failed", text.into());
        }
        let connected = self.cards.iter().filter(|c| c.display.is_some()).count();
        let mut text = format!("Pripojené {connected}");
        if let Some(all) = self.sockets {
            let of = match all {
                4 | 6 | 7 => "zo",
                _ => "z",
            };
            text.push_str(&format!(" {of} {all}"));
        }
        let missing = self.cards.iter().filter(|c| c.missing.is_some()).count();
        let words = match missing {
            0 => return ("ok", text),
            1 => "displej chýba",
            2..=4 => "displeje chýbajú",
            _ => "displejov chýba",
        };
        ("failed", format!("{text}, {missing} {words}"))
    }
}
