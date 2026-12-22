//! The displays and Spout senders there now, read when the preset page asks (#40).

use std::sync::Mutex;
use std::time::{Duration, Instant};
use wb_core::preset_edit::Inventory;

/// Requests within this long share one read, so any number of open pages costs one. An open page
/// asks every 5 s (`wb_ui::presets::REFRESH`).
pub const KEEP: Duration = Duration::from_secs(4);

pub struct InventorySource {
    read: Box<dyn Fn() -> Inventory + Send + Sync>,
    last: Mutex<Option<(Instant, Inventory)>>,
}

impl InventorySource {
    pub fn new(read: impl Fn() -> Inventory + Send + Sync + 'static) -> Self {
        Self {
            read: Box::new(read),
            last: Mutex::new(None),
        }
    }

    /// Blocks while the displays are read (a few ms).
    pub fn get(&self) -> Inventory {
        let mut last = self.last.lock().expect("inventory lock poisoned");
        if let Some((at, inv)) = last.as_ref() {
            if at.elapsed() < KEEP {
                return inv.clone();
            }
        }
        let inv = (self.read)();
        // A page that stays open asks all the time; the log gets what changed.
        if last.as_ref().is_none_or(|(_, l)| *l != inv) {
            let on_desktop = inv.displays.iter().filter(|d| d.on_desktop).count();
            tracing::info!(
                displays = inv.displays.len(),
                on_desktop,
                senders = ?inv.senders,
                "displays or senders changed"
            );
        }
        *last = Some((Instant::now(), inv.clone()));
        inv
    }
}

/// Reads the card's displays and the Spout senders, listed or named in `file`. Neither takes anything from the engine.
#[cfg(windows)]
pub fn read(cfg: &wb_core::config::Config, file: &wb_core::preset::PresetFile) -> Inventory {
    use wb_core::preset_edit::{sender_names, SeenDisplay, SenderInfo};
    let started = Instant::now();
    let displays = wb_scanout::list_displays().unwrap_or_else(|e| {
        tracing::warn!(err = ?e, "displays not readable for the preset page");
        vec![]
    });
    let seen = displays
        .into_iter()
        .map(|d| SeenDisplay {
            monitor: d.monitor,
            name: d.name,
            vendor: d.vendor,
            modes: d.modes,
            connector: d.connector,
            on_desktop: !d.specialized,
        })
        .collect();
    let senders = sender_names(wb_spout::list_senders(), file, cfg)
        .into_iter()
        .filter_map(|name| {
            let i = wb_spout::read_info(&name)?;
            Some(SenderInfo {
                name,
                width: i.width,
                height: i.height,
            })
        })
        .collect();
    let inv = Inventory::from_seen(seen, senders, cfg);
    tracing::debug!(
        displays = inv.displays.len(),
        senders = inv.senders.len(),
        took_ms = started.elapsed().as_millis() as u64,
        "inventory read"
    );
    inv
}
