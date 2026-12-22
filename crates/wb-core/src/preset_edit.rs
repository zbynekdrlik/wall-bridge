//! Editing one preset on the web page (#40): pictures cut from Spout senders on one side,
//! displays on the other. Pure, so the page only draws it.

use crate::config::Config;
use crate::connector::Connector;
use crate::preset::{Crop, Mode, Output, Preset, PresetError, Source, MAX_OUTPUTS};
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

/// The displays joined into the wide output, as `config.toml` defines them. Which sockets they
/// hang on is not known: while they are joined Windows shows one display.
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
}

impl Inventory {
    /// What the page may offer of what is there: no virtual displays, and the joined wall only
    /// as `surround`.
    pub fn from_seen(seen: Vec<SeenDisplay>, senders: Vec<SenderInfo>, cfg: &Config) -> Inventory {
        let wall = cfg.topology.enabled.then_some(cfg.wall.monitor.as_str());
        Inventory {
            displays: seen
                .into_iter()
                .filter(|d| d.vendor != VENDOR_MICROSOFT)
                .filter(|d| !wall.is_some_and(|w| d.monitor.contains(w)))
                .map(|d| DisplayInfo {
                    monitor: d.monitor,
                    name: d.name,
                    modes: order_modes(&d.modes),
                    connector: d.connector,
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
pub(crate) fn same_display(a: &str, b: &str) -> bool {
    a.contains(b) || b.contains(a)
}

impl Draft {
    /// The preset's outputs, then the connected displays it does not use yet.
    pub fn open(p: &Preset, inv: &Inventory) -> Draft {
        let mut d = Draft {
            name: p.name.clone(),
            surround: p.surround,
            pictures: vec![],
            outputs: vec![],
        };
        for o in &p.outputs {
            let picture = o.source.as_ref().map(|s| d.picture_index(s));
            let connected = if p.surround {
                inv.surround
                    .as_ref()
                    .is_some_and(|s| same_display(&s.monitor, &o.monitor))
            } else {
                inv.displays
                    .iter()
                    .any(|i| same_display(&i.monitor, &o.monitor))
            };
            d.outputs.push(DraftOutput {
                monitor: o.monitor.clone(),
                mode: o.mode,
                picture,
                connected,
            });
        }
        if !p.surround {
            d.add_displays(inv);
        }
        d
    }

    fn picture_index(&mut self, s: &Source) -> usize {
        if let Some(i) = self.pictures.iter().position(|p| p == s) {
            return i;
        }
        self.pictures.push(s.clone());
        self.pictures.len() - 1
    }

    fn add_displays(&mut self, inv: &Inventory) {
        for i in &inv.displays {
            if self.outputs.len() >= MAX_OUTPUTS {
                return;
            }
            if !self
                .outputs
                .iter()
                .any(|o| same_display(&o.monitor, &i.monitor))
            {
                self.outputs.push(DraftOutput {
                    monitor: i.monitor.clone(),
                    mode: i.modes.first().copied(),
                    picture: None,
                    connected: true,
                });
            }
        }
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
            }];
        } else {
            self.outputs.clear();
            self.add_displays(inv);
        }
        self.surround = on;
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

    /// Sets one number of a slice, kept inside a picture of `width` × `height`.
    pub fn set_side(&mut self, picture: usize, side: Side, value: u32, width: u32, height: u32) {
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

    /// The preset to save. A display that is neither connected nor used is left out.
    pub fn preset(&self) -> Preset {
        Preset {
            name: self.name.trim().to_string(),
            surround: self.surround,
            outputs: self
                .outputs
                .iter()
                .filter(|o| o.connected || o.picture.is_some())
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
            None => {
                let s = inv.senders.iter().find(|s| s.name == p.sender)?;
                (s.width, s.height)
            }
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
