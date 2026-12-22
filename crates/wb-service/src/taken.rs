//! Which displays the engine took off the Windows desktop for a preset with separate displays
//! (#40). Windows keeps a display off the desktop for good and does not say who asked, so the
//! list is a file: also after a restart only our own ones are put back, never one that the user
//! removed in Settings.

use crate::atomic::write_atomic;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;
use tracing::{info, warn};

pub struct Taken {
    path: PathBuf,
    ids: Mutex<BTreeSet<String>>,
}

impl Taken {
    /// A missing file is an empty list.
    pub fn open(path: PathBuf) -> Taken {
        let read = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).map_err(std::io::Error::from),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeSet::new()),
            Err(e) => Err(e),
        };
        let ids = Mutex::new(read.unwrap_or_else(|e| {
            warn!(path = %path.display(), err = %e, "list of taken displays not readable");
            BTreeSet::new()
        }));
        Taken { path, ids }
    }

    pub fn ids(&self) -> Vec<String> {
        self.lock().iter().cloned().collect()
    }

    /// The displays that a worker has just taken off the desktop.
    pub fn add(&self, monitors: Vec<String>) {
        if !monitors.is_empty() {
            let mut ids = self.lock();
            ids.extend(monitors);
            self.store(&ids);
        }
    }

    /// Puts back every display on the list that `stays` leaves out. `put_back` answers whether
    /// the display is on the desktop now; one that is not (unplugged) stays on the list.
    pub fn give_back(&self, stays: impl Fn(&str) -> bool, put_back: impl Fn(&str) -> bool) {
        let mut ids = self.lock();
        let before = ids.len();
        ids.retain(|id| {
            let keep = stays(id) || !put_back(id);
            if !keep {
                info!(monitor = %id, "display given back to the desktop");
            }
            keep
        });
        if ids.len() != before {
            self.store(&ids);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.ids.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn store(&self, ids: &BTreeSet<String>) {
        if let Err(e) = write_atomic(&self.path, ids) {
            warn!(path = %self.path.display(), err = ?e, "list of taken displays not saved");
        }
    }
}
