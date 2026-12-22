//! The displays and Spout senders there now, read when the preset page asks (#40).

use std::sync::Mutex;
use std::time::{Duration, Instant};
use wb_core::preset_edit::Inventory;

/// Requests within this long share one read, so any number of open pages costs one.
pub const KEEP: Duration = Duration::from_secs(2);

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
        *last = Some((Instant::now(), inv.clone()));
        inv
    }
}

/// Reads the card's displays and Spout's sender list. Neither takes anything from the engine.
#[cfg(windows)]
pub fn read(cfg: &wb_core::config::Config) -> Inventory {
    use wb_core::preset_edit::{SeenDisplay, SenderInfo};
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
        })
        .collect();
    let senders = wb_spout::list_senders()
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
    tracing::info!(
        displays = inv.displays.len(),
        senders = inv.senders.len(),
        took_ms = started.elapsed().as_millis() as u64,
        "inventory read"
    );
    inv
}
