//! Editing one preset on the web page (#40): pictures cut from Spout senders on one side,
//! displays on the other. Pure, so the page only draws it.

use crate::config::Config;
use crate::connector::Connector;
use crate::preset::{
    pick_mode, Crop, Mode, Output, Preset, PresetError, PresetFile, Source, MAX_OUTPUTS,
};
use crate::status::same_make;
use serde::{Deserialize, Serialize};

/// A display the card sees now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayInfo {
    /// Display.Core StableMonitorId.
    pub monitor: String,
    /// What the display calls itself, e.g. "LG ULTRAWIDE".
    pub name: String,
    pub modes: Vec<Mode>,
    /// The socket it hangs on; `None` = unknown.
    #[serde(default)]
    pub connector: Option<Connector>,
    /// It is on the Windows desktop, so the engine cannot open it.
    #[serde(default)]
    pub on_desktop: bool,
}

impl DisplayInfo {
    /// The card's title after its number, and the line under it: the socket and the display's
    /// name, or only the name.
    pub fn title(&self) -> (String, Option<String>) {
        match &self.connector {
            Some(c) => (c.label(), Some(self.name.clone())),
            None => (self.name.clone(), None),
        }
    }
}

/// The displays joined into the wide output, as `config.toml` defines them. While they
/// are joined Windows shows one display; their sockets are told by [`crate::sockets`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinedDisplays {
    pub count: usize,
    /// The mode of each of them.
    pub each: Mode,
    /// Size of the wide picture.
    pub width: u32,
    pub height: u32,
}

impl JoinedDisplays {
    /// "3 × displej 2560 × 1080, spolu 7680 × 1080, 60 Hz".
    pub fn text(&self) -> String {
        format!(
            "{} × displej {} × {}, spolu {} × {}, {}",
            self.count,
            self.each.width,
            self.each.height,
            self.width,
            self.height,
            rate_text(self.each.hz_milli)
        )
    }
}

/// A Spout sender that is there now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderInfo {
    pub name: String,
    pub width: u32,
    pub height: u32,
}

/// What the page can offer: `GET /api/inventory`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    pub displays: Vec<DisplayInfo>,
    pub senders: Vec<SenderInfo>,
    /// The joined wide output of `config.toml`, without a source.
    pub surround: Option<Output>,
    /// What `surround` is joined from.
    #[serde(default)]
    pub joined: Option<JoinedDisplays>,
    /// The joined wall is there now; `surround` says only how it would be.
    #[serde(default)]
    pub wall_there: bool,
}

/// PCI vendor of Windows' software adapter, where virtual displays hang.
const VENDOR_MICROSOFT: u32 = 0x1414;

/// A connected display as Display.Core reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenDisplay {
    pub monitor: String,
    pub name: String,
    /// PCI vendor of its adapter.
    pub vendor: u32,
    /// (width, height, mHz), the preferred size first; may repeat.
    pub modes: Vec<(u32, u32, u32)>,
    pub connector: Option<Connector>,
    pub on_desktop: bool,
}

impl SeenDisplay {
    /// No virtual display, and not the joined wall, which is offered only as `surround`.
    pub fn is_output(vendor: u32, monitor: &str, cfg: &Config) -> bool {
        let wall = cfg.topology.enabled && monitor.contains(&cfg.wall.monitor);
        vendor != VENDOR_MICROSOFT && !wall
    }
}

impl Inventory {
    /// What the page may offer of what is there: no virtual displays, and the joined wall only
    /// as `surround`.
    pub fn from_seen(seen: Vec<SeenDisplay>, senders: Vec<SenderInfo>, cfg: &Config) -> Inventory {
        let wall = cfg.topology.enabled.then_some(cfg.wall.monitor.as_str());
        Inventory {
            wall_there: wall.is_some_and(|w| seen.iter().any(|d| same_display(&d.monitor, w))),
            displays: seen
                .into_iter()
                .filter(|d| SeenDisplay::is_output(d.vendor, &d.monitor, cfg))
                .map(|d| DisplayInfo {
                    monitor: d.monitor,
                    name: d.name,
                    modes: order_modes(&d.modes),
                    connector: d.connector,
                    on_desktop: d.on_desktop,
                })
                .collect(),
            senders,
            joined: wall.map(|_| JoinedDisplays {
                count: cfg.topology.ids.len(),
                each: Mode {
                    width: cfg.topology.width,
                    height: cfg.topology.height,
                    hz_milli: cfg.topology.freq * 1000,
                },
                width: cfg.wall.width,
                height: cfg.wall.height,
            }),
            surround: wall.map(|w| Output {
                monitor: w.to_string(),
                mode: Some(Mode {
                    width: cfg.wall.width,
                    height: cfg.wall.height,
                    hz_milli: cfg.topology.freq * 1000,
                }),
                source: None,
            }),
        }
    }

    /// The display that this id, or a part of it, means.
    pub fn display(&self, monitor: &str) -> Option<&DisplayInfo> {
        self.displays
            .iter()
            .find(|i| same_display(&i.monitor, monitor))
    }

    /// The size of a sender's picture; `None` = it is not sent now, so nobody knows.
    pub fn sender_size(&self, name: &str) -> Option<(u32, u32)> {
        let s = self.senders.iter().find(|s| s.name == name)?;
        (s.width > 0 && s.height > 0).then_some((s.width, s.height))
    }
}

/// The senders to look up: Spout's own list, then those a preset or the config names. Another
/// program's clean-up can take a live sender off the list.
pub fn sender_names(listed: Vec<String>, file: &PresetFile, cfg: &Config) -> Vec<String> {
    let outputs = file.presets.iter().flat_map(|p| &p.outputs);
    let named = outputs.filter_map(|o| o.source.as_ref()).map(|s| &s.sender);
    let mut names = listed;
    for n in named.chain([&cfg.sender.name]) {
        if !names.contains(n) {
            names.push(n.clone());
        }
    }
    names
}

/// The preferred size nearest 60 Hz (what an output without a mode gets), then the biggest and
/// fastest first.
fn order_modes(seen: &[(u32, u32, u32)]) -> Vec<Mode> {
    let first = seen.first().and_then(|p| {
        seen.iter()
            .filter(|m| (m.0, m.1) == (p.0, p.1))
            .min_by_key(|m| m.2.abs_diff(60_000))
    });
    let mut rest = seen.to_vec();
    rest.sort_unstable_by_key(|m| std::cmp::Reverse((m.0 * m.1, *m)));
    rest.dedup();
    rest.retain(|m| Some(m) != first);
    first
        .into_iter()
        .chain(&rest)
        .map(|&(width, height, hz_milli)| Mode {
            width,
            height,
            hz_milli,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftOutput {
    pub monitor: String,
    pub mode: Option<Mode>,
    /// Index into [`Draft::pictures`]; `None` = black.
    pub picture: Option<usize>,
    /// The display is there now.
    pub connected: bool,
    pub on_desktop: bool,
    /// It is a part of the preset; else its card only offers the display.
    pub used: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub surround: bool,
    pub pictures: Vec<Source>,
    pub outputs: Vec<DraftOutput>,
}

/// Which number of a slice is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    X,
    Y,
    Width,
    Height,
}

/// Whether two monitor ids, one maybe only a part, mean the same display.
pub fn same_display(a: &str, b: &str) -> bool {
    a.contains(b) || b.contains(a)
}

impl Draft {
    /// The preset's outputs, then the connected displays it does not use. A new preset gets the
    /// displays the engine can open.
    pub fn open(p: &Preset, inv: &Inventory) -> Draft {
        let mut d = Draft {
            name: p.name.clone(),
            surround: p.surround,
            pictures: vec![],
            outputs: vec![],
        };
        for o in &p.outputs {
            let picture = o.source.as_ref().map(|s| d.picture_index(s));
            d.outputs.push(DraftOutput {
                monitor: o.monitor.clone(),
                mode: o.mode,
                picture,
                connected: false,
                on_desktop: false,
                used: true,
            });
        }
        d.refresh(inv);
        if p.outputs.is_empty() {
            d.use_all();
        }
        d
    }

    /// Other displays may be there now. What was edited stays, and a new display is only
    /// offered.
    pub fn refresh(&mut self, inv: &Inventory) {
        if self.surround {
            for o in &mut self.outputs {
                let wide = inv.surround.as_ref();
                o.connected = wide.is_some_and(|s| same_display(&s.monitor, &o.monitor));
            }
            return;
        }
        for o in &mut self.outputs {
            let display = inv.display(&o.monitor);
            o.connected = display.is_some();
            o.on_desktop = display.is_some_and(|i| i.on_desktop);
        }
        self.outputs.retain(|o| o.used || o.connected);
        let (desktop, free): (Vec<_>, Vec<_>) = inv.displays.iter().partition(|i| i.on_desktop);
        for i in free.into_iter().chain(desktop) {
            let same = |o: &DraftOutput| same_display(&o.monitor, &i.monitor);
            if !self.outputs.iter().any(same) {
                self.outputs.push(DraftOutput {
                    monitor: i.monitor.clone(),
                    mode: i.modes.first().copied(),
                    picture: None,
                    connected: true,
                    on_desktop: i.on_desktop,
                    used: false,
                });
            }
        }
    }

    /// A display on the desktop may be the operator's own: it is only offered.
    fn use_all(&mut self) {
        for i in 0..self.outputs.len() {
            if !self.outputs[i].on_desktop {
                self.set_used(i, true);
            }
        }
    }

    fn used(&self) -> usize {
        self.outputs.iter().filter(|o| o.used).count()
    }

    /// Whether the card's switch "use in the preset" works.
    pub fn can_use(&self, output: usize) -> bool {
        self.outputs
            .get(output)
            .is_some_and(|o| o.used || self.used() < MAX_OUTPUTS)
    }

    /// Puts the display into the preset, or leaves it out: the engine then does not touch it.
    pub fn set_used(&mut self, output: usize, on: bool) {
        if self.can_use(output) {
            self.outputs[output].used = on;
        }
    }

    /// The connected displays that an output of the preset can be given.
    pub fn free_displays<'a>(&self, inv: &'a Inventory) -> Vec<&'a DisplayInfo> {
        let taken = |i: &DisplayInfo| {
            let mut used = self.outputs.iter().filter(|o| o.used);
            used.any(|o| same_display(&o.monitor, &i.monitor))
        };
        inv.displays.iter().filter(|i| !taken(i)).collect()
    }

    /// The output moves to another display with its picture, and with its mode when the display
    /// offers it.
    pub fn give(&mut self, output: usize, monitor: &str, inv: &Inventory) {
        let free = self.free_displays(inv);
        let Some(to) = free.into_iter().find(|i| i.monitor == monitor) else {
            return;
        };
        let Some(o) = self.outputs.get_mut(output).filter(|o| o.used) else {
            return;
        };
        o.monitor = to.monitor.clone();
        o.connected = true;
        o.on_desktop = to.on_desktop;
        if !to.modes.is_empty() {
            let kept = o.mode.and_then(|m| pick_mode(&to.modes, m));
            o.mode = Some(to.modes[kept.unwrap_or(0)]);
        }
        // The display's own card.
        self.outputs
            .retain(|o| o.used || !same_display(&o.monitor, monitor));
    }

    /// Whether the output's display is a panel of the wall that is joined now: it is not there by
    /// itself, and the engine parts the wall when the preset is switched on.
    pub fn in_wall(&self, output: usize, inv: &Inventory) -> bool {
        let (Some(o), Some(wide)) = (self.outputs.get(output), &inv.surround) else {
            return false;
        };
        inv.wall_there && !self.surround && !o.connected && same_make(&o.monitor, &wide.monitor)
    }

    /// Said above the cards when the preset's displays and the connected ones do not match.
    pub fn fit_note(&self, inv: &Inventory) -> Option<String> {
        if self.surround {
            return None;
        }
        let missing = (0..self.outputs.len())
            .filter(|&i| {
                let o = &self.outputs[i];
                o.used && !o.connected && !self.in_wall(i, inv)
            })
            .count();
        let free = self.free_displays(inv).len();
        if missing == 0 {
            return (free > 0 && self.used() == MAX_OUTPUTS).then(|| {
                format!(
                    "Preset môže použiť najviac {MAX_OUTPUTS} displeje. \
                     Nepoužité pripojené displeje: {free}."
                )
            });
        }
        let what = match free {
            0 => "Tieto výstupy vynechaj, alebo pripoj ďalšie displeje.",
            n if n < missing => {
                "Vyber im displej na ich kartách. Na všetky displeje nestačia: \
                 ostatné výstupy vynechaj, alebo pripoj ďalšie."
            }
            _ => "Vyber im displej na ich kartách.",
        };
        Some(format!(
            "Výstupy bez pripojeného displeja: {missing}, voľné pripojené displeje: {free}. {what}"
        ))
    }

    fn picture_index(&mut self, s: &Source) -> usize {
        if let Some(i) = self.pictures.iter().position(|p| p == s) {
            return i;
        }
        self.pictures.push(s.clone());
        self.pictures.len() - 1
    }

    /// Joins the displays into the configured wide output, or parts them. The first picture
    /// goes to the wide output.
    pub fn set_surround(&mut self, on: bool, inv: &Inventory) {
        if on == self.surround {
            return;
        }
        if on {
            let Some(wide) = &inv.surround else { return };
            self.outputs = vec![DraftOutput {
                monitor: wide.monitor.clone(),
                mode: wide.mode,
                picture: (!self.pictures.is_empty()).then_some(0),
                connected: true,
                on_desktop: false,
                used: true,
            }];
            self.surround = true;
        } else {
            self.surround = false;
            self.outputs.clear();
            self.refresh(inv);
            self.use_all();
        }
    }

    /// The sender's picture in `cols` × `rows` equal slices (1 × 1 = whole). Its slices until
    /// now go, and outputs that showed them turn black.
    pub fn cut(&mut self, s: &SenderInfo, cols: u32, rows: u32) {
        self.remove(&s.name);
        let whole = cols * rows == 1;
        let (w, h) = (s.width / cols, s.height / rows);
        for r in 0..rows {
            for c in 0..cols {
                self.pictures.push(Source {
                    sender: s.name.clone(),
                    crop: (!whole).then_some(Crop {
                        x: c * w,
                        y: r * h,
                        width: w,
                        height: h,
                    }),
                });
            }
        }
    }

    /// Takes the sender out of the preset; outputs that showed it turn black.
    pub fn remove(&mut self, sender: &str) {
        let old = std::mem::take(&mut self.pictures);
        let mut moved = vec![None; old.len()];
        for (i, p) in old.into_iter().enumerate() {
            if p.sender != sender {
                moved[i] = Some(self.pictures.len());
                self.pictures.push(p);
            }
        }
        for o in &mut self.outputs {
            o.picture = o.picture.and_then(|i| moved[i]);
        }
    }

    /// Sets one number of a slice, kept inside a picture of `size` (`None` = not known).
    pub fn set_side(&mut self, picture: usize, side: Side, value: u32, size: Option<(u32, u32)>) {
        let (width, height) = size.unwrap_or((u32::MAX, u32::MAX));
        let Some(c) = self.pictures.get_mut(picture).and_then(|p| p.crop.as_mut()) else {
            return;
        };
        match side {
            Side::X => c.x = value.min(width),
            Side::Y => c.y = value.min(height),
            Side::Width => c.width = value,
            Side::Height => c.height = value,
        }
        c.width = c.width.min(width - c.x.min(width));
        c.height = c.height.min(height - c.y.min(height));
    }

    /// How large the sender's picture is drawn: as it is now, else as far as its slices reach.
    pub fn drawn_size(&self, sender: &str, inv: &Inventory) -> (u32, u32) {
        inv.sender_size(sender).unwrap_or_else(|| {
            self.pictures
                .iter()
                .filter(|p| p.sender == sender)
                .filter_map(|p| p.crop)
                .map(|c| (c.x.saturating_add(c.width), c.y.saturating_add(c.height)))
                .reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
                .unwrap_or((1920, 1080))
        })
    }

    /// The preset to save.
    pub fn preset(&self) -> Preset {
        Preset {
            name: self.name.trim().to_string(),
            surround: self.surround,
            outputs: self
                .outputs
                .iter()
                .filter(|o| o.used)
                .map(|o| Output {
                    monitor: o.monitor.clone(),
                    mode: o.mode,
                    source: o.picture.and_then(|i| self.pictures.get(i)).cloned(),
                })
                .collect(),
        }
    }

    /// "Arena - 4K – výrez 2", or "– celý obraz".
    pub fn picture_label(&self, picture: usize) -> String {
        let Some(p) = self.pictures.get(picture) else {
            return String::new();
        };
        if p.crop.is_none() {
            return format!("{} – celý obraz", p.sender);
        }
        let n = self.pictures[..=picture]
            .iter()
            .filter(|q| q.sender == p.sender)
            .count();
        format!("{} – výrez {n}", p.sender)
    }

    /// Said on the card of an output whose picture has another size than its mode.
    pub fn size_note(&self, output: usize, inv: &Inventory) -> Option<String> {
        let o = self.outputs.get(output)?;
        let m = o.mode?;
        let p = self.pictures.get(o.picture?)?;
        let (w, h) = match p.crop {
            Some(c) => (c.width, c.height),
            None => inv.sender_size(&p.sender)?,
        };
        ((w, h) != (m.width, m.height)).then(|| {
            format!(
                "Obraz má {w} × {h}, výstup {} × {}. Obraz sa prispôsobí veľkosti výstupu.",
                m.width, m.height
            )
        })
    }
}

/// "59,94 Hz", "60 Hz".
pub fn rate_text(hz_milli: u32) -> String {
    let (whole, part) = (hz_milli / 1000, hz_milli % 1000);
    if part == 0 {
        return format!("{whole} Hz");
    }
    let digits = format!("{part:03}");
    format!("{whole},{} Hz", digits.trim_end_matches('0'))
}

/// What the page says when a preset cannot be saved.
pub fn error_text(e: &PresetError) -> String {
    match e {
        PresetError::EmptyName => "Zadaj názov presetu.".into(),
        PresetError::DuplicateName(n) => format!("Preset s názvom „{n}“ už existuje."),
        PresetError::NoActive(n) => format!("Zapnutý preset „{n}“ sa nedá odstrániť."),
        PresetError::OutputCount(0) => "Preset nemá žiadny výstup.".into(),
        PresetError::OutputCount(n) => {
            format!("Preset má {n} výstupov, karta ich zvládne najviac {MAX_OUTPUTS}.")
        }
        PresetError::SurroundOutputs(_) => "Spojený široký obraz má jediný výstup.".into(),
        PresetError::EmptyMonitor => "Jeden výstup nemá určený displej.".into(),
        PresetError::DuplicateMonitor(m) => format!("Displej {m} je v presete dvakrát."),
        PresetError::EmptySender(m) => format!("Výstup {m} nemá určený obraz z Resolume."),
        PresetError::EmptyCrop(m) => format!("Výrez na výstupe {m} má nulovú veľkosť."),
    }
}
