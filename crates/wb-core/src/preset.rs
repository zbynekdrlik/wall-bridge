//! Output presets (#40): a saved layout says which display gets which Spout sender (or a slice
//! of it), at what resolution and rate. Kept in `presets.json`; the web page edits it.

use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// The card drives at most four displays.
pub const MAX_OUTPUTS: usize = 4;
/// How far a display's real rate may be from the wanted one (59.978 Hz is the wall's 60 Hz).
pub const RATE_TOLERANCE_MILLI: u32 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    /// Refresh rate in mHz: 59 940 = 59.94 Hz.
    pub hz_milli: u32,
}

/// A slice of the sender's picture, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Crop {
    /// The part of the slice that lies in a picture of this size (`None` = nothing does).
    pub fn within(&self, width: u32, height: u32) -> Option<Crop> {
        let w = self.width.min(width.saturating_sub(self.x));
        let h = self.height.min(height.saturating_sub(self.y));
        (w > 0 && h > 0).then_some(Crop {
            width: w,
            height: h,
            ..*self
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// Spout sender name.
    pub sender: String,
    /// `None` = the whole picture.
    pub crop: Option<Crop>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    /// Substring of the display's Display.Core StableMonitorId.
    pub monitor: String,
    /// `None` = the display's preferred resolution nearest 60 Hz.
    pub mode: Option<Mode>,
    /// `None` = black.
    pub source: Option<Source>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub name: String,
    /// The displays of `config.toml`'s `[topology]` are joined into one wide output.
    pub surround: bool,
    pub outputs: Vec<Output>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetFile {
    /// Name of the preset on the outputs.
    pub active: String,
    pub presets: Vec<Preset>,
}

/// [`PresetFile`] as it lies in `presets.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredPresets {
    active: String,
    presets: Vec<Preset>,
    /// "SNV" was the unedited wall of `config.toml` when this was written, so it is taken from
    /// there again. Files from before this mark do not have it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    snv_from_config: bool,
}

impl StoredPresets {
    pub fn open(self, cfg: &Config) -> PresetFile {
        let mut presets = self.presets;
        if self.snv_from_config {
            let wall = PresetFile::config_wall(cfg);
            for p in presets.iter_mut().filter(|p| p.name == wall.name) {
                *p = wall.clone();
            }
        }
        PresetFile {
            active: self.active,
            presets,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresetError {
    EmptyName,
    DuplicateName(String),
    NoActive(String),
    OutputCount(usize),
    SurroundOutputs(usize),
    EmptyMonitor,
    DuplicateMonitor(String),
    /// The output (its monitor) whose source names no sender.
    EmptySender(String),
    /// The output (its monitor) whose slice has no area.
    EmptyCrop(String),
}

impl Preset {
    pub fn validate(&self) -> Result<(), PresetError> {
        if self.name.trim().is_empty() {
            return Err(PresetError::EmptyName);
        }
        let n = self.outputs.len();
        if n == 0 || n > MAX_OUTPUTS {
            return Err(PresetError::OutputCount(n));
        }
        if self.surround && n != 1 {
            return Err(PresetError::SurroundOutputs(n));
        }
        for (i, o) in self.outputs.iter().enumerate() {
            if o.monitor.trim().is_empty() {
                return Err(PresetError::EmptyMonitor);
            }
            // The id is matched as a substring, so a part of another output's id is that display.
            let same = |e: &Output| {
                e.monitor.contains(o.monitor.as_str()) || o.monitor.contains(e.monitor.as_str())
            };
            if self.outputs[..i].iter().any(same) {
                return Err(PresetError::DuplicateMonitor(o.monitor.clone()));
            }
            if let Some(s) = &o.source {
                if s.sender.trim().is_empty() {
                    return Err(PresetError::EmptySender(o.monitor.clone()));
                }
                if s.crop.is_some_and(|c| c.width == 0 || c.height == 0) {
                    return Err(PresetError::EmptyCrop(o.monitor.clone()));
                }
            }
        }
        Ok(())
    }
}

impl PresetFile {
    /// The wall of `config.toml` as the built-in preset "SNV".
    fn config_wall(cfg: &Config) -> Preset {
        Preset {
            name: "SNV".to_string(),
            surround: cfg.topology.enabled,
            outputs: vec![Output {
                monitor: cfg.wall.monitor.clone(),
                mode: Some(Mode {
                    width: cfg.wall.width,
                    height: cfg.wall.height,
                    hz_milli: cfg.topology.freq * 1000,
                }),
                source: Some(Source {
                    sender: cfg.sender.name.clone(),
                    crop: None,
                }),
            }],
        }
    }

    /// The file of an installation that has none yet: today's wall as the preset "SNV".
    pub fn from_config(cfg: &Config) -> PresetFile {
        let wall = PresetFile::config_wall(cfg);
        PresetFile {
            active: wall.name.clone(),
            presets: vec![wall],
        }
    }

    pub fn to_stored(&self, cfg: &Config) -> StoredPresets {
        StoredPresets {
            active: self.active.clone(),
            presets: self.presets.clone(),
            snv_from_config: self.follows_config(cfg),
        }
    }

    /// The preset "SNV" is the wall of `config.toml`, so a change there reaches the wall.
    pub fn follows_config(&self, cfg: &Config) -> bool {
        self.presets.contains(&PresetFile::config_wall(cfg))
    }

    pub fn active_preset(&self) -> Option<&Preset> {
        self.presets.iter().find(|p| p.name == self.active)
    }

    pub fn validate(&self) -> Result<(), PresetError> {
        let mut seen = HashSet::new();
        for p in &self.presets {
            p.validate()?;
            if !seen.insert(p.name.as_str()) {
                return Err(PresetError::DuplicateName(p.name.clone()));
            }
        }
        match self.active_preset() {
            Some(_) => Ok(()),
            None => Err(PresetError::NoActive(self.active.clone())),
        }
    }
}

/// Index of the offered mode to use: the wanted size at the nearest rate. A display that does
/// not offer it gives `None`; another mode is never taken silently.
pub fn pick_mode(offered: &[Mode], want: Mode) -> Option<usize> {
    offered
        .iter()
        .enumerate()
        .filter(|(_, m)| (m.width, m.height) == (want.width, want.height))
        .map(|(i, m)| (i, m.hz_milli.abs_diff(want.hz_milli)))
        .filter(|&(_, d)| d <= RATE_TOLERANCE_MILLI)
        .min_by_key(|&(_, d)| d)
        .map(|(i, _)| i)
}
