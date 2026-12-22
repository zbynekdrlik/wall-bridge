//! What the engine does for a preset (#40): one [`OutputPlan`] for each worker thread, and the
//! check of the displays before a running preset is taken off the outputs.

use crate::config::Config;
use crate::preset::{Mode, Output, Preset, PresetFile, Source};
use crate::preset_edit::error_text;
use crate::status::{specialized_from_targets, wall_target_present};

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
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
    let open = |o: Output| OutputPlan {
        monitor: o.monitor,
        mode: None,
        source: o.source,
        scale: false,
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

/// Checks the displays of `to` while `from` still runs, so a preset whose displays are not
/// there never makes the outputs dark. `targets` are the lines of `wb_scanout::list_targets`.
/// A wall that is yet to be joined cannot be checked: its display does not exist before.
pub fn preflight(from: &Plan, to: &Plan, targets: &[String]) -> Result<(), String> {
    if joins(from, to) {
        return Ok(());
    }
    let faults: Vec<String> = to
        .outputs
        .iter()
        .filter_map(|o| {
            let m = &o.monitor;
            if !wall_target_present(targets, m) {
                let joined = from.surround && !to.surround;
                Some(format!(
                    "Displej {m} nie je pripojený{}.",
                    if joined {
                        " alebo je ešte spojený v Surrounde"
                    } else {
                        ""
                    }
                ))
            } else if !specialized_from_targets(targets, m) {
                Some(format!(
                    "Displej {m} je na pracovnej ploche Windows, treba ho z nej odobrať \
                     (Nastavenia, Rozšírené zobrazenie)."
                ))
            } else {
                None
            }
        })
        .collect();
    if faults.is_empty() {
        Ok(())
    } else {
        Err(faults.join(" "))
    }
}
