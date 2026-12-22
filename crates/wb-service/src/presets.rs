//! The output presets on disk (#40): `presets.json` beside `config.toml`.

use crate::atomic::write_atomic;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use tokio::sync::oneshot;
use tracing::{error, info};
use wb_core::config::Config;
use wb_core::preset::{Preset, PresetError, PresetFile, StoredPresets};

#[derive(Debug)]
pub enum SaveError {
    Invalid(PresetError),
    /// `presets.json` was unreadable at start; it is not overwritten.
    Damaged(String),
    /// No preset has this name.
    Unknown(String),
    /// The list on the page is not the one here: someone else saved meanwhile.
    Stale,
    /// The active preset is saved only once its new form ran.
    ActiveChanged,
    Io(io::Error),
    /// The engine did not do it; the text says why (for the page).
    Refused(String),
}

/// A preset the page wants on the outputs. The engine answers once it runs or was given up, and
/// makes it the active one itself ([`PresetStore::confirm`]).
pub struct SwitchRequest {
    pub preset: Preset,
    pub reply: oneshot::Sender<Result<(), String>>,
}

/// A new form of the preset to switch on. It is saved only when it has come up.
pub struct Edit {
    pub preset: Preset,
    /// The list it was edited from.
    pub base: Vec<Preset>,
}

struct Inner {
    file: PresetFile,
    /// A preset is being tried.
    held: bool,
    damaged: Option<String>,
}

pub struct PresetStore {
    path: PathBuf,
    cfg: Config,
    inner: Mutex<Inner>,
    /// To the engine that runs the presets; `None` where none does (tests, the fixture).
    engine: Mutex<Option<mpsc::Sender<SwitchRequest>>>,
}

impl PresetStore {
    /// Reads `path`. Without the file, today's wall from `config.toml` is the only preset, and
    /// nothing is written until the first save. A damaged file gives the same preset, so the
    /// wall still runs, and refuses saves until someone repairs or removes it.
    pub fn open(path: PathBuf, cfg: &Config) -> PresetStore {
        let (file, damaged) = match read(&path, cfg) {
            Ok(Some(f)) => {
                info!(path = %path.display(), active = %f.active, presets = f.presets.len(), snv_from_config = f.follows_config(cfg), "presets read");
                (f, None)
            }
            Ok(None) => {
                info!(path = %path.display(), "no presets file, using the wall from the config");
                (PresetFile::from_config(cfg), None)
            }
            Err(e) => {
                error!(path = %path.display(), err = %e, "presets file is damaged, using the wall from the config");
                (PresetFile::from_config(cfg), Some(e))
            }
        };
        PresetStore {
            path,
            cfg: cfg.clone(),
            inner: Mutex::new(Inner {
                file,
                held: false,
                damaged,
            }),
            engine: Mutex::new(None),
        }
    }

    pub fn get(&self) -> PresetFile {
        self.inner
            .lock()
            .expect("presets lock poisoned")
            .file
            .clone()
    }

    /// Replaces the list of presets, which was edited from `base`. The active one stays active
    /// and as it is, so a start of the engine always finds a form that ran.
    pub fn save(&self, base: &[Preset], presets: Vec<Preset>) -> Result<PresetFile, SaveError> {
        let mut inner = self.inner.lock().expect("presets lock poisoned");
        if let Some(e) = &inner.damaged {
            return Err(SaveError::Damaged(e.clone()));
        }
        if inner.held {
            return Err(SaveError::Refused(
                "Práve sa zapína preset, ulož o chvíľu.".into(),
            ));
        }
        if base != inner.file.presets {
            return Err(SaveError::Stale);
        }
        let file = PresetFile {
            active: inner.file.active.clone(),
            presets,
        };
        file.validate().map_err(SaveError::Invalid)?;
        if file.active_preset() != inner.file.active_preset() {
            return Err(SaveError::ActiveChanged);
        }
        self.store(&mut inner, file)
    }

    /// While a preset is tried nothing else is saved, so its confirmation overwrites nobody.
    pub fn hold(&self, on: bool) {
        self.inner.lock().expect("presets lock poisoned").held = on;
    }

    /// From now on [`PresetStore::switch`] asks the holder of the returned end.
    pub fn connect_engine(&self) -> mpsc::Receiver<SwitchRequest> {
        let (tx, rx) = mpsc::channel();
        *self.engine.lock().expect("presets lock poisoned") = Some(tx);
        rx
    }

    /// Puts the preset `name` on the outputs, as saved or in the form of `edit`, and makes it the
    /// active one. Takes as long as
    /// the outputs need to come up, or to come back (minutes when the displays are joined first).
    pub async fn switch(&self, name: &str, edit: Option<Edit>) -> Result<PresetFile, SaveError> {
        let preset = {
            let inner = self.inner.lock().expect("presets lock poisoned");
            if let Some(e) = &inner.damaged {
                return Err(SaveError::Damaged(e.clone()));
            }
            let found = inner.file.presets.iter().find(|p| p.name == name);
            let saved = found.ok_or_else(|| SaveError::Unknown(name.to_string()))?;
            match edit {
                None => saved.clone(),
                Some(e) if e.base != inner.file.presets => return Err(SaveError::Stale),
                Some(e) if e.preset.name != name => {
                    return Err(SaveError::Unknown(e.preset.name));
                }
                Some(e) => {
                    e.preset.validate().map_err(SaveError::Invalid)?;
                    e.preset
                }
            }
        };
        let engine = self.engine.lock().expect("presets lock poisoned").clone();
        let Some(engine) = engine else {
            return self.confirm(&preset);
        };
        let (reply, answer) = oneshot::channel();
        let gone = |_| SaveError::Refused("Služba sa práve vypína.".into());
        engine
            .send(SwitchRequest { preset, reply })
            .map_err(|_| gone(()))?;
        match answer.await {
            Ok(Ok(())) => Ok(self.get()),
            Ok(Err(why)) => Err(SaveError::Refused(why)),
            Err(_) => Err(gone(())),
        }
    }

    /// `preset` runs: this form of it is the active one from now on.
    pub fn confirm(&self, preset: &Preset) -> Result<PresetFile, SaveError> {
        let mut inner = self.inner.lock().expect("presets lock poisoned");
        inner.held = false;
        self.make_active(&mut inner, preset)
    }

    fn make_active(&self, inner: &mut Inner, preset: &Preset) -> Result<PresetFile, SaveError> {
        if let Some(e) = &inner.damaged {
            return Err(SaveError::Damaged(e.clone()));
        }
        let mut presets = inner.file.presets.clone();
        match presets.iter_mut().find(|p| p.name == preset.name) {
            Some(p) => *p = preset.clone(),
            None => presets.push(preset.clone()),
        }
        let file = PresetFile {
            active: preset.name.clone(),
            presets,
        };
        self.store(inner, file)
    }

    /// [`PresetStore::confirm`] for a preset that came up long after it was wanted. `before` is
    /// its entry from when it was given up; a newer one is not overwritten.
    pub fn confirm_late(
        &self,
        preset: &Preset,
        before: Option<&Preset>,
    ) -> Result<PresetFile, SaveError> {
        let mut inner = self.inner.lock().expect("presets lock poisoned");
        let now = inner.file.presets.iter().find(|p| p.name == preset.name);
        // Saved meanwhile in the very form that runs now: nothing is lost.
        if now != before && now != Some(preset) {
            return Err(SaveError::Stale);
        }
        self.make_active(&mut inner, preset)
    }

    fn store(&self, inner: &mut Inner, file: PresetFile) -> Result<PresetFile, SaveError> {
        file.validate().map_err(SaveError::Invalid)?;
        write_atomic(&self.path, &file.to_stored(&self.cfg)).map_err(SaveError::Io)?;
        info!(path = %self.path.display(), active = %file.active, presets = file.presets.len(), "presets saved");
        inner.file = file.clone();
        Ok(file)
    }
}

fn read(path: &Path, cfg: &Config) -> Result<Option<PresetFile>, String> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let stored: StoredPresets = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let file = stored.open(cfg);
    file.validate().map_err(|e| format!("{e:?}"))?;
    Ok(Some(file))
}
