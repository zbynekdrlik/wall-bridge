//! The displays and Spout senders the preset page offers (#40).
//!
//! Reading the displays with their modes asks the card and cost the running wall 1-2 refreshes
//! (SNV, 22.12.2026). So it is done at the engine's start, for a newly connected display and on
//! the page's button; every other request is answered from the copy.
//!
//! The card's sockets (#47) are read through NVAPI every [`LOOK_EVERY`], which costs the wall
//! nothing.

use std::sync::Mutex;
use std::time::{Duration, Instant};
use tracing::{info, warn};
use wb_core::config::Config;
use wb_core::display_watch::{DisplayWatch, Look};
use wb_core::preset_edit::{same_display, Inventory, SeenDisplay, SenderInfo};
use wb_core::sockets::{OutputId, Overview, Read, SocketWatch};
use wb_core::status::Status;

/// Requests within this long share one look at the senders, and presses of the button one read
/// of the displays. An open page asks every 5 s (`wb_ui::presets::REFRESH`).
pub const KEEP: Duration = Duration::from_secs(4);

/// How often [`InventorySource::look`] is called.
pub const LOOK_EVERY: Duration = Duration::from_secs(5);

/// Reads the displays; the given ones are known and not asked again. `None` = it failed.
type ReadDisplays = dyn Fn(&[SeenDisplay]) -> Option<Vec<SeenDisplay>> + Send + Sync;

struct Displays {
    seen: Vec<SeenDisplay>,
    watch: DisplayWatch,
    read_at: Instant,
}

pub struct InventorySource {
    cfg: Config,
    read_displays: Box<ReadDisplays>,
    read_senders: Box<dyn Fn() -> Vec<SenderInfo> + Send + Sync>,
    displays: Mutex<Displays>,
    senders: Mutex<Option<(Instant, Vec<SenderInfo>)>>,
    sockets: Mutex<SocketWatch>,
}

impl InventorySource {
    /// Reads the displays, so it is made before the outputs start.
    pub fn new(
        cfg: Config,
        read_displays: impl Fn(&[SeenDisplay]) -> Option<Vec<SeenDisplay>> + Send + Sync + 'static,
        read_senders: impl Fn() -> Vec<SenderInfo> + Send + Sync + 'static,
    ) -> Self {
        let wall = cfg.topology.enabled.then(|| cfg.wall.monitor.clone());
        let mut displays = Displays {
            seen: vec![],
            watch: DisplayWatch::new(wall),
            read_at: Instant::now(),
        };
        displays.read(&read_displays, &[], "start");
        Self {
            cfg,
            read_displays: Box::new(read_displays),
            read_senders: Box::new(read_senders),
            displays: Mutex::new(displays),
            senders: Mutex::new(None),
            sockets: Mutex::new(SocketWatch::new(&[], vec![])),
        }
    }

    /// The card's display ids, read once before the outputs start. Without them (no NVIDIA
    /// driver) the page says that the card does not answer.
    pub fn with_sockets(mut self, ids: &[OutputId]) -> Self {
        let panels = self.cfg.topology.ids.clone();
        self.sockets = Mutex::new(SocketWatch::new(ids, panels));
        self
    }

    /// A read of the sockets.
    pub fn look_at_sockets(&self, read: Read) {
        let mut sockets = self.sockets.lock().expect("sockets lock poisoned");
        let failed = read.as_ref().err().cloned();
        let what = format!("{read:?}");
        if sockets.look(read) {
            match failed {
                Some(err) => warn!(%err, "the card does not say what hangs on its sockets"),
                None => info!(displays = %what, "displays on the card's sockets"),
            }
        }
    }

    /// Every socket of the card and what the running preset makes of it, from the copy.
    pub fn overview(&self, status: &Status) -> Overview {
        let windows = {
            let displays = self.displays.lock().expect("inventory lock poisoned");
            displays.seen.clone()
        };
        let sockets = self.sockets.lock().expect("sockets lock poisoned");
        sockets.overview(&status.preset.plan, &status.outputs, &windows)
    }

    /// What is there, without asking the card.
    pub fn get(&self) -> Inventory {
        let senders = {
            let mut last = self.senders.lock().expect("inventory lock poisoned");
            match last.as_ref() {
                Some((at, s)) if at.elapsed() < KEEP => s.clone(),
                _ => {
                    let now = (self.read_senders)();
                    // A page that stays open asks all the time; the log gets what changed.
                    if last.as_ref().is_none_or(|(_, s)| *s != now) {
                        info!(senders = ?now, "spout senders for the preset page");
                    }
                    *last = Some((Instant::now(), now.clone()));
                    now
                }
            }
        };
        let seen = {
            let displays = self.displays.lock().expect("inventory lock poisoned");
            displays.seen.clone()
        };
        let mut inventory = Inventory::from_seen(seen, senders, &self.cfg);
        let sockets = self.sockets.lock().expect("sockets lock poisoned");
        sockets.name_displays(&mut inventory.displays);
        inventory
    }

    /// The displays connected now (`wb_scanout::list_targets`). A new one is read once.
    pub fn look(&self, targets: &[String]) {
        let mut d = self.displays.lock().expect("inventory lock poisoned");
        let Look::Changed { now, read } = d.watch.look(targets) else {
            return;
        };
        info!(displays = ?now, read, "connected displays changed");
        d.seen.retain_mut(|s| {
            let there = now.iter().find(|(id, _)| *id == s.monitor);
            if let Some((_, on_desktop)) = there {
                s.on_desktop = *on_desktop;
            }
            there.is_some()
        });
        if read {
            let known = d.seen.clone();
            d.read(&self.read_displays, &known, "new display");
        }
    }

    /// The user wants the displays read again. `running` are those that show a picture now:
    /// their modes are taken from the copy.
    pub fn read_again(&self, running: &[String]) -> Inventory {
        {
            let mut d = self.displays.lock().expect("inventory lock poisoned");
            if d.read_at.elapsed() >= KEEP {
                let runs = |s: &&SeenDisplay| running.iter().any(|r| same_display(r, &s.monitor));
                let known: Vec<_> = d.seen.iter().filter(runs).cloned().collect();
                d.read(&self.read_displays, &known, "asked for on the page");
                d.watch.look_afresh();
            }
        }
        self.get()
    }
}

impl Displays {
    /// A failed read keeps the last displays.
    fn read(&mut self, read: &ReadDisplays, known: &[SeenDisplay], why: &str) {
        let started = Instant::now();
        let got = read(known);
        self.read_at = Instant::now();
        let took_ms = started.elapsed().as_millis() as u64;
        match got {
            Some(seen) => {
                info!(why, displays = seen.len(), took_ms, "displays read");
                let ids = seen.iter().map(|s| s.monitor.clone()).collect();
                self.watch.displays_read(ids);
                self.seen = seen;
            }
            None => warn!(why, took_ms, "displays not readable for the preset page"),
        }
    }
}

/// Asks the card for its displays, except the `known` ones and those that are never offered.
#[cfg(windows)]
pub fn read_displays(cfg: &Config, known: &[SeenDisplay]) -> Option<Vec<SeenDisplay>> {
    let copy = |vendor: u32, monitor: &str| {
        let k = known.iter().find(|k| k.monitor == monitor);
        let k = k.filter(|k| !k.modes.is_empty());
        if k.is_none() && SeenDisplay::is_output(vendor, monitor, cfg) {
            return None;
        }
        Some(wb_scanout::Display {
            monitor: monitor.to_string(),
            name: k.map(|k| k.name.clone()).unwrap_or_default(),
            specialized: false,
            vendor,
            modes: k.map(|k| k.modes.clone()).unwrap_or_default(),
            connector: k.and_then(|k| k.connector),
        })
    };
    let displays = wb_scanout::list_displays(copy)
        .inspect_err(|e| warn!(err = ?e, "display list failed"))
        .ok()?;
    Some(
        displays
            .into_iter()
            .map(|d| SeenDisplay {
                monitor: d.monitor,
                name: d.name,
                vendor: d.vendor,
                modes: d.modes,
                connector: d.connector,
                on_desktop: !d.specialized,
            })
            .collect(),
    )
}

/// Reads the Spout senders, listed or named in `file`, from shared memory.
#[cfg(windows)]
pub fn read_senders(cfg: &Config, file: &wb_core::preset::PresetFile) -> Vec<SenderInfo> {
    wb_core::preset_edit::sender_names(wb_spout::list_senders(), file, cfg)
        .into_iter()
        .filter_map(|name| {
            let i = wb_spout::read_info(&name)?;
            Some(SenderInfo {
                name,
                width: i.width,
                height: i.height,
            })
        })
        .collect()
}

/// Calls [`InventorySource::look`] for good.
#[cfg(windows)]
pub fn watch(source: &InventorySource) {
    loop {
        std::thread::sleep(LOOK_EVERY);
        match wb_scanout::list_targets() {
            Ok(t) => source.look(&t),
            Err(e) => warn!(err = ?e, "list display targets failed"),
        }
    }
}

/// Reads the sockets for good.
#[cfg(windows)]
pub fn watch_sockets(
    source: &InventorySource,
    card: &wb_topology::sockets::Sockets,
    ids: &[OutputId],
) {
    loop {
        let started = Instant::now();
        let read = card.read(ids);
        let took_ms = started.elapsed().as_millis() as u64;
        tracing::debug!(took_ms, ok = read.is_ok(), "sockets read");
        source.look_at_sockets(read);
        std::thread::sleep(LOOK_EVERY);
    }
}
