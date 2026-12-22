//! Surround keeper: reads the Mosaic layout every few seconds, restores it through NVAPI when
//! it has drifted or collapsed (Separate → FormGrid → VerifyGrid → Specialize), and reports
//! into the status. It never touches a layout that matches the definition.

use crate::api::Shared;
use crate::supervisor::KeepSurround;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracing::{error, info, warn};
use wb_core::config::{drift_warnings, Config};
use wb_core::status::{foreign_span, specialized_from_targets, wall_target_present};
use wb_core::topology::{decide, span_live, Grid, KeeperAction, KeeperHistory, Step, WallDef};
use wb_topology::{Nvapi, RawGrid, PINNED};

/// Let the driver settle after each grid change (the reference scripts wait 3 s).
const SETTLE: Duration = Duration::from_secs(3);
/// Wait after the Settings toggle before reading the specialization again.
const SPECIALIZE_SETTLE: Duration = Duration::from_secs(5);

/// A child process without a console window: the engine is a GUI-subsystem exe, so a console
/// child would pop a new window on the operator's desktop.
fn hidden(program: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut c = std::process::Command::new(program);
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Local time as `yyyy-MM-ddTHH:mm:ss` (for PowerShell's StartTime comparison).
fn local_now() -> String {
    hidden("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-Date -Format s",
        ])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "2000-01-01T00:00:00".into())
}

fn os_build() -> Option<u32> {
    let out = hidden("reg")
        .args([
            "query",
            r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "/v",
            "CurrentBuild",
        ])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .last()?
        .parse()
        .ok()
}

/// Raw grids to set: wall displays from the pinned template, kept grids exactly as read.
fn to_raw(grids: &[Grid], def: &WallDef, read: &[RawGrid], pinned: &RawGrid) -> Vec<RawGrid> {
    grids
        .iter()
        .map(|g| {
            let kept = g.ids.len() == 1 && def.keep_single.contains(&g.ids[0]);
            match read.iter().find(|r| kept && r.to_grid() == *g) {
                Some(r) => *r,
                None => RawGrid::from_grid(g, pinned),
            }
        })
        .collect()
}

fn targets() -> Vec<String> {
    wb_scanout::list_targets().unwrap_or_else(|e| {
        warn!(err = ?e, "list display targets failed");
        Vec::new()
    })
}

fn is_specialized(monitor: &str) -> bool {
    specialized_from_targets(&targets(), monitor)
}

/// The proven Settings toggle (`tools\spec_toggle.ps1`, UIA on "Remove display from desktop").
fn specialize(script: &PathBuf, settings_name: &str) -> Result<(), String> {
    let started = local_now();
    let out = hidden("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(script)
        .args(["-Target", settings_name, "-Want", "on"])
        .output()
        .map_err(|e| format!("spawn {}: {e:?}", script.display()))?;
    info!(
        code = ?out.status.code(),
        stdout = %String::from_utf8_lossy(&out.stdout).trim(),
        stderr = %String::from_utf8_lossy(&out.stderr).trim(),
        "specialization toggle ran"
    );
    // The toggle leaves Settings open; close only the window it opened, never one the
    // operator had open before.
    let close = format!(
        "Get-Process SystemSettings -ErrorAction SilentlyContinue | Where-Object {{ $_.StartTime -ge [datetime]'{started}' }} | Stop-Process -Force"
    );
    let _ = hidden("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &close])
        .output();
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("spec_toggle exit {:?}", out.status.code()))
    }
}

fn restore(
    nv: &Nvapi,
    def: &WallDef,
    steps: &[Step],
    cfg: &Config,
    pinned: &RawGrid,
    script: &PathBuf,
) -> bool {
    for step in steps {
        let read = match nv.read_raw() {
            Ok(r) => r,
            Err(e) => {
                error!(?step, err = %e, "restore: read failed");
                return false;
            }
        };
        let current: Vec<Grid> = read.iter().map(RawGrid::to_grid).collect();
        info!(?step, ?current, "restore step");
        match step {
            Step::Separate | Step::FormGrid => {
                let want = if *step == Step::Separate {
                    def.separate_grids(&current)
                } else {
                    def.formed_grids(&current)
                };
                if let Err(e) = nv.set_raw(&to_raw(&want, def, &read, pinned)) {
                    error!(?step, ?want, err = %e, "restore: set grids failed");
                    return false;
                }
                std::thread::sleep(SETTLE);
            }
            Step::VerifyGrid => {
                if !def.matches(&current) {
                    error!(?current, "restore: layout still differs after re-forming");
                    return false;
                }
            }
            Step::Specialize => {
                let t = targets();
                if specialized_from_targets(&t, &cfg.wall.monitor) {
                    continue;
                }
                // Never toggle a span that is not the wall (generic EDIDs, 5760 wide).
                if !wall_target_present(&t, &cfg.wall.monitor) {
                    error!(monitor = %cfg.wall.monitor, foreign = ?foreign_span(&t, &cfg.wall.monitor), "restore: the wall's display target is not there, not specializing");
                    return false;
                }
                warn!("wall is back on the desktop, removing it again");
                if let Err(e) = specialize(script, &cfg.topology.settings_name) {
                    error!(err = %e, "restore: specialization toggle failed");
                }
                std::thread::sleep(SPECIALIZE_SETTLE);
                if !is_specialized(&cfg.wall.monitor) {
                    error!("restore: wall still on the desktop");
                    return false;
                }
            }
        }
    }
    true
}

/// `reacquire`: set after a re-specialization, so the engine drops its stale target.
/// `keep`: the running preset has a Surround; without one the layout is neither read nor changed.
pub fn run(cfg: Config, status: Shared, reacquire: Arc<AtomicBool>, keep: KeepSurround) {
    let def = cfg.topology.wall_def();
    let pinned = RawGrid::from_bytes(PINNED).expect("pinned grid blob");
    let script = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("tools").join("spec_toggle.ps1")))
        .unwrap_or_else(|| PathBuf::from(r"tools\spec_toggle.ps1"));
    let mut h = KeeperHistory::default();
    let mut nv: Option<Nvapi> = None;
    let mut gave_up_logged = false;
    let os = os_build();
    info!(?def, os_build = ?os, script = %script.display(), "surround keeper starting");

    let every = Duration::from_secs(cfg.topology.check_every_s.max(1));
    let mut was_kept = true;
    loop {
        // Held until this check is done, so a preset never changes in the middle of a restore.
        let kept = keep.lock().expect("keep lock");
        if was_kept != *kept {
            was_kept = *kept;
            info!(kept = was_kept, "surround of the running preset");
        }
        if !*kept {
            h.not_kept();
            let live_targets = targets();
            let mut st = status.write().expect("status lock");
            st.set_specialized(&live_targets);
            st.topology.matches = h.matches;
            st.topology.failures = 0;
            st.topology.gave_up = h.gave_up;
            st.warnings.clear();
            drop(st);
            drop(kept);
            std::thread::sleep(every);
            continue;
        }
        if nv.is_none() {
            match Nvapi::load() {
                Ok(n) => nv = Some(n),
                Err(e) => warn!(err = %e, "NVAPI not available, retrying"),
            }
        }
        let driver = nv.as_ref().and_then(|n| n.driver_version().ok());
        let read = match &nv {
            Some(n) => n
                .read_raw()
                .map(|r| r.iter().map(RawGrid::to_grid).collect::<Vec<_>>()),
            None => Err("NVAPI not loaded".to_string()),
        };
        if let Err(e) = &read {
            warn!(err = %e, "topology read failed");
        }
        let was = h.matches;
        let was_missing = h.missing.clone();
        // Off the vblank path: this thread may list the Display.Core targets. The engine's own
        // flag is stale: Windows can put the wall back on the desktop under a held target.
        let live_targets = targets();
        let specialized = specialized_from_targets(&live_targets, &cfg.wall.monitor);
        let span_live = {
            let st = status.read().expect("status lock");
            span_live(
                st.display.target_acquired,
                specialized,
                (st.display.width, st.display.height),
                (cfg.wall.width, cfg.wall.height),
            )
        };
        let action = decide(&def, read.clone(), span_live, specialized, &mut h, now_ms());
        if was_missing != h.missing {
            warn!(missing = ?h.missing, "wall displays listed changed (missing ones are not restored)");
        }
        if was != h.matches {
            info!(matches = h.matches, span_live, unknown = h.unknown, grids = ?read, "topology changed");
        }
        match action {
            KeeperAction::None => {}
            KeeperAction::GiveUp => {
                if !gave_up_logged {
                    error!(
                        failures = h.failures(now_ms()),
                        "surround keeper gave up, needs attention"
                    );
                    gave_up_logged = true;
                }
            }
            KeeperAction::Restore(steps) => {
                warn!(?steps, grids = ?read, "surround layout differs from the definition, restoring");
                let ok = nv
                    .as_ref()
                    .map(|n| restore(n, &def, &steps, &cfg, &pinned, &script))
                    .unwrap_or(false);
                h.restore_finished(now_ms(), ok);
                if ok && steps.contains(&Step::Specialize) {
                    info!("asking the engine to re-acquire the re-specialized wall");
                    reacquire.store(true, Ordering::SeqCst);
                }
                if ok {
                    h.matches = true;
                    info!("surround layout restored");
                } else {
                    error!(failures = h.failures(now_ms()), "surround restore failed");
                }
            }
        }

        if !h.gave_up {
            gave_up_logged = false;
        }
        let mut warnings = drift_warnings(&cfg.topology, os, driver);
        if h.unknown {
            warnings.push("Surround: wall displays not visible and the wall not acquired".into());
        }
        if !h.missing.is_empty() {
            let ids: Vec<String> = h.missing.iter().map(|id| format!("0x{id:08x}")).collect();
            warnings.push(format!(
                "Surround: wall TVs not detected ({}), are they switched on?",
                ids.join(", ")
            ));
        }
        if let Some(id) = foreign_span(&live_targets, &cfg.wall.monitor) {
            warnings.push(format!(
                "Surround span {id} is not the wall {}: TVs off when it was formed?",
                cfg.wall.monitor
            ));
        }
        // With the live wall span a read error is expected (NVAPI -130, #19): no warning.
        if h.read_errors >= 3 && !span_live {
            warnings.push(format!(
                "Surround layout unreadable ({} reads)",
                h.read_errors
            ));
        }
        let mut st = status.write().expect("status lock");
        st.set_specialized(&live_targets);
        st.topology.matches = h.matches;
        st.topology.last_restore_ms = h.last_restore_ms;
        st.topology.failures = h.failures(now_ms()) as u32;
        st.topology.gave_up = h.gave_up;
        st.warnings = warnings;
        drop(st);
        drop(kept);
        std::thread::sleep(every);
    }
}
