//! What the engine does for a preset (#40): one [`OutputPlan`] for each worker thread, and the
//! check of the displays before a running preset is taken off the outputs.

use crate::config::Config;
use crate::preset::{Mode, Output, Preset, PresetFile, Source};
use crate::preset_edit::error_text;
use crate::status::{same_make, wall_target_present};

/// One display, its picture and how to open it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputPlan {
    /// Substring of the display's StableMonitorId.
    pub monitor: String,
    /// `None` = the preferred resolution nearest 60 Hz.
    pub mode: Option<Mode>,
    /// `None` = black.
    pub source: Option<Source>,
    /// A picture of another size is drawn scaled to the output. Off for the wall of
    /// `config.toml`, which keeps the top-left part, as before the presets.
    pub scale: bool,
    /// The engine takes the display off the Windows desktop itself. The joined wall is the
    /// keeper's.
    pub take: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// The preset's name.
    pub name: String,
    /// The keeper holds the displays of `config.toml`'s `[topology]` joined.
    pub surround: bool,
    pub outputs: Vec<OutputPlan>,
}

impl Plan {
    /// The output that the top-level status fields and `/api/windows` describe: the first one
    /// with a picture.
    pub fn lead(&self) -> usize {
        self.outputs
            .iter()
            .position(|o| o.source.is_some())
            .unwrap_or(0)
    }

    /// Both put the same on the same displays; only the name may differ.
    pub fn same_outputs(&self, other: &Plan) -> bool {
        self.surround == other.surround && self.outputs == other.outputs
    }
}

/// The wall of `config.toml`, opened as before the presets: in its preferred mode, unscaled.
pub fn config_wall(cfg: &Config) -> Plan {
    let wall = PresetFile::from_config(cfg).presets.remove(0);
    as_config_wall(wall)
}

fn as_config_wall(p: Preset) -> Plan {
    let take = !p.surround;
    let open = |o: Output| OutputPlan {
        monitor: o.monitor,
        mode: None,
        source: o.source,
        scale: false,
        take,
    };
    Plan {
        name: p.name,
        surround: p.surround,
        outputs: p.outputs.into_iter().map(open).collect(),
    }
}

/// The plan of a preset, or in words why this PC cannot run it.
pub fn plan(p: &Preset, cfg: &Config) -> Result<Plan, String> {
    let wall = PresetFile::from_config(cfg).presets.remove(0);
    if p.surround == wall.surround && p.outputs == wall.outputs {
        return Ok(as_config_wall(p.clone()));
    }
    p.validate().map_err(|e| error_text(&e))?;
    if p.surround {
        // The keeper joins the displays as `config.toml` says, so the output must be that wall.
        if !cfg.topology.enabled {
            return Err("Spojenie displejov (Surround) je na tomto počítači vypnuté.".into());
        }
        let o = &p.outputs[0];
        if !o.monitor.contains(&cfg.wall.monitor) {
            return Err(format!(
                "Displej {} nie je spojený široký výstup tohto počítača.",
                o.monitor
            ));
        }
        let size = (cfg.wall.width, cfg.wall.height);
        if o.mode.is_some_and(|m| (m.width, m.height) != size) {
            return Err(format!(
                "Spojený široký výstup má rozlíšenie {} × {}, iné sa nedá nastaviť.",
                size.0, size.1
            ));
        }
    } else if cfg.topology.enabled {
        // The keeper parts the joined wall for this preset, so that output would vanish.
        let joined = |o: &&Output| o.monitor.contains(&cfg.wall.monitor);
        if let Some(o) = p.outputs.iter().find(joined) {
            return Err(format!(
                "Displej {} je spojený široký výstup a v presete so samostatnými displejmi nie je.",
                o.monitor
            ));
        }
    }
    Ok(Plan {
        name: p.name.clone(),
        surround: p.surround,
        outputs: p
            .outputs
            .iter()
            .map(|o| OutputPlan {
                monitor: o.monitor.clone(),
                mode: o.mode,
                source: o.source.clone(),
                scale: true,
                take: !p.surround,
            })
            .collect(),
    })
}

/// The plan at the engine's start: the active preset, or the wall of `config.toml` and the
/// reason when the active one cannot run on this PC.
pub fn boot_plan(file: &PresetFile, cfg: &Config) -> (Plan, Option<String>) {
    let active = match file.active_preset() {
        Some(p) => plan(p, cfg),
        None => Err(format!("Preset „{}“ neexistuje.", file.active)),
    };
    match active {
        Ok(p) => (p, None),
        Err(why) => (
            config_wall(cfg),
            Some(format!(
                "Preset „{}“ sa nedá zapnúť, beží stena z config.toml. {why}",
                file.active
            )),
        ),
    }
}

/// Whether the keeper first has to join the displays for `to`.
pub fn joins(from: &Plan, to: &Plan) -> bool {
    to.surround && !from.surround
}

/// Whether the keeper first has to part the joined wall for `to`.
pub fn parts(from: &Plan, to: &Plan) -> bool {
    from.surround && !to.surround
}

/// Checks the displays of `to` while `from` still runs, so a preset whose displays are not
/// there never makes the outputs dark. `targets` are the lines of `wb_scanout::list_targets`.
/// A wall that is yet to be joined cannot be checked, nor can the panels of a joined one: they
/// do not exist now. A panel is told by its make.
pub fn preflight(from: &Plan, to: &Plan, targets: &[String]) -> Result<(), String> {
    if joins(from, to) {
        return Ok(());
    }
    let inside = |m: &str| parts(from, to) && from.outputs.iter().any(|w| same_make(m, &w.monitor));
    let faults: Vec<String> = to
        .outputs
        .iter()
        .map(|o| o.monitor.as_str())
        .filter(|m| !wall_target_present(targets, m) && !inside(m))
        .map(|m| format!("Displej {m} nie je pripojený."))
        .collect();
    if faults.is_empty() {
        Ok(())
    } else {
        Err(faults.join(" "))
    }
}
