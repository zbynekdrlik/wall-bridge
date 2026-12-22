//! The output presets on disk (#40): `presets.json` beside `config.toml`.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tracing::{error, info};
use wb_core::config::Config;
use wb_core::preset::{Preset, PresetError, PresetFile};

#[derive(Debug)]
pub enum SaveError {
    Invalid(PresetError),
    /// `presets.json` was unreadable at start; it is not overwritten.
    Damaged(String),
    /// No preset has this name.
    Unknown(String),
    Io(io::Error),
}

struct Inner {
    file: PresetFile,
    damaged: Option<String>,
}

pub struct PresetStore {
    path: PathBuf,
    inner: Mutex<Inner>,
}

impl PresetStore {
    /// Reads `path`. Without the file, today's wall from `config.toml` is the only preset, and
    /// nothing is written until the first save. A damaged file gives the same preset, so the
    /// wall still runs, and refuses saves until someone repairs or removes it.
    pub fn open(path: PathBuf, cfg: &Config) -> PresetStore {
        let (file, damaged) = match read(&path) {
            Ok(Some(f)) => {
                info!(path = %path.display(), active = %f.active, presets = f.presets.len(), "presets read");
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
            inner: Mutex::new(Inner { file, damaged }),
        }
    }

    pub fn get(&self) -> PresetFile {
        self.inner
            .lock()
            .expect("presets lock poisoned")
            .file
            .clone()
    }

    /// Replaces the list of presets. The active one stays active, so it must be in the list.
    pub fn save(&self, presets: Vec<Preset>) -> Result<PresetFile, SaveError> {
        let mut inner = self.inner.lock().expect("presets lock poisoned");
        if let Some(e) = &inner.damaged {
            return Err(SaveError::Damaged(e.clone()));
        }
        let file = PresetFile {
            active: inner.file.active.clone(),
            presets,
        };
        self.store(&mut inner, file)
    }

    /// Makes the preset `name` the active one.
    pub fn activate(&self, name: &str) -> Result<PresetFile, SaveError> {
        let mut inner = self.inner.lock().expect("presets lock poisoned");
        if let Some(e) = &inner.damaged {
            return Err(SaveError::Damaged(e.clone()));
        }
        if !inner.file.presets.iter().any(|p| p.name == name) {
            return Err(SaveError::Unknown(name.to_string()));
        }
        let file = PresetFile {
            active: name.to_string(),
            presets: inner.file.presets.clone(),
        };
        self.store(&mut inner, file)
    }

    fn store(&self, inner: &mut Inner, file: PresetFile) -> Result<PresetFile, SaveError> {
        file.validate().map_err(SaveError::Invalid)?;
        write_atomic(&self.path, &file).map_err(SaveError::Io)?;
        info!(path = %self.path.display(), active = %file.active, presets = file.presets.len(), "presets saved");
        inner.file = file.clone();
        Ok(file)
    }
}

fn read(path: &Path) -> Result<Option<PresetFile>, String> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let file: PresetFile = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    file.validate().map_err(|e| format!("{e:?}"))?;
    Ok(Some(file))
}

/// A power cut leaves the old file or the new one, never half of it.
pub(crate) fn write_atomic(path: &Path, file: &impl serde::Serialize) -> io::Result<()> {
    let part = path.with_extension("json.part");
    let mut f = fs::File::create(&part)?;
    f.write_all(&serde_json::to_vec_pretty(file)?)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&part, path)
}
