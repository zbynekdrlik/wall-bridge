//! Surround keeper: reads the Mosaic layout every few seconds, restores it through NVAPI when
//! it has drifted or collapsed (Separate → FormGrid → VerifyGrid → Specialize), parts it for a
//! preset with separate displays (#40), and reports into the status. It never touches a layout
//! that matches the definition.

use crate::api::Shared;
use crate::supervisor::KeepSurround;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, TryLockError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracing::{error, info, warn};
use wb_core::config::{drift_warnings, Config};
use wb_core::status::{
    foreign_span, panels_off_desktop, same_make, specialized_from_targets, wall_target_present,
};
use wb_core::topology::{
    decide, list_panels, part, span_live, Grid, KeeperAction, KeeperHistory, Step, WallDef,
};
use wb_topology::{Nvapi, RawGrid, PINNED};

/// Let the driver settle after each grid change (the reference scripts wait 3 s).
const SETTLE: Duration = Duration::from_secs(3);
/// How soon another preset is noticed between two checks.
const LOOK: Duration = Duration::from_millis(200);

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

fn restore(nv: &Nvapi, def: &WallDef, steps: &[Step], cfg: &Config, pinned: &RawGrid) -> bool {
    let wall = cfg.wall.monitor.as_str();
    for step in steps {
        if *step == Step::Desktop {
            info!(?step, "restore step");
            if let Err(e) = wb_scanout::set_off_desktop(|id| same_make(id, wall), false) {
                error!(?step, err = ?e, "restore: the wall does not go back to the desktop");
                return false;
            }
            std::thread::sleep(SETTLE);
            continue;
        }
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
            Step::Desktop => {}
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
                if let Err(e) = wb_scanout::set_off_desktop(|id| id.contains(wall), true) {
                    error!(err = ?e, "restore: wall still on the desktop");
                    return false;
                }
            }
        }
    }
    true
}

/// `reacquire`: set after a re-specialization, so the engine drops its stale target.
/// `keep`: the running preset has a Surround; without one a joined wall is parted and then left
/// alone.
pub fn run(cfg: Config, status: Shared, reacquire: Arc<AtomicBool>, keep: KeepSurround) {
    let def = cfg.topology.wall_def();
    let pinned = RawGrid::from_bytes(PINNED).expect("pinned grid blob");
    let mut h = KeeperHistory::default();
    let mut nv: Option<Nvapi> = None;
    let mut gave_up_logged = false;
    let os = os_build();
    info!(?def, os_build = ?os, "surround keeper starting");

    let every = Duration::from_secs(cfg.topology.check_every_s.max(1));
    let mut was_kept = true;
    loop {
        // Held until this check is done, so a preset never changes in the middle of a restore.
        let kept = keep.lock().expect("keep lock");
        if was_kept != *kept {
            was_kept = *kept;
            info!(kept = was_kept, "surround of the running preset");
            h.start_over();
        }
        if nv.is_none() {
            match Nvapi::load() {
                Ok(n) => nv = Some(n),
                Err(e) => warn!(err = %e, "NVAPI not available, retrying"),
            }
        }
        if !*kept {
            if wall_target_present(&targets(), &cfg.wall.monitor) {
                let action = part(&mut h, now_ms());
                act(&action, nv.as_ref(), &def, &cfg, &pinned, &mut h);
            }
            let live_targets = targets();
            let mut st = status.write().expect("status lock");
            st.set_specialized(&live_targets);
            st.topology.matches = true;
            st.topology.last_restore_ms = h.last_restore_ms;
            st.topology.failures = h.failures(now_ms()) as u32;
            st.topology.gave_up = h.gave_up;
            st.warnings.clear();
            drop(st);
            drop(kept);
            rest(every, &keep, was_kept);
            continue;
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
        let apart = panels_off_desktop(&live_targets, &cfg.wall.monitor);
        let action = if apart {
            list_panels(&mut h, now_ms())
        } else {
            decide(&def, read.clone(), span_live, specialized, &mut h, now_ms())
        };
        if was_missing != h.missing {
            warn!(missing = ?h.missing, "wall displays listed changed (missing ones are not restored)");
        }
        if was != h.matches {
            info!(matches = h.matches, span_live, unknown = h.unknown, grids = ?read, "topology changed");
        }
        if action == KeeperAction::GiveUp && !gave_up_logged {
            error!(
                failures = h.failures(now_ms()),
                "surround keeper gave up, needs attention"
            );
            gave_up_logged = true;
        }
        if let KeeperAction::Restore(steps) = &action {
            warn!(?steps, grids = ?read, "surround layout differs from the definition, restoring");
        }
        let ok = act(&action, nv.as_ref(), &def, &cfg, &pinned, &mut h);
        if let (true, KeeperAction::Restore(steps)) = (ok, &action) {
            if steps.contains(&Step::Specialize) {
                h.matches = true;
                info!("surround layout restored, asking the engine to re-acquire the wall");
                reacquire.store(true, Ordering::SeqCst);
            } else {
                // The panels are listed now: join them in the next check, without a wait.
                continue;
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
        rest(every, &keep, was_kept);
    }
}

/// Does what was decided and counts the outcome. `true` = a restore ran and succeeded.
fn act(
    action: &KeeperAction,
    nv: Option<&Nvapi>,
    def: &WallDef,
    cfg: &Config,
    pinned: &RawGrid,
    h: &mut KeeperHistory,
) -> bool {
    let KeeperAction::Restore(steps) = action else {
        return false;
    };
    let ok = nv.is_some_and(|n| restore(n, def, steps, cfg, pinned));
    h.restore_finished(now_ms(), ok);
    if ok {
        info!(?steps, "surround steps done");
    } else {
        error!(
            ?steps,
            failures = h.failures(now_ms()),
            "surround restore failed"
        );
    }
    ok
}

/// Waits for the next check, or until another preset wants the wall otherwise.
fn rest(every: Duration, keep: &KeepSurround, kept: bool) {
    let until = Instant::now() + every;
    while Instant::now() < until {
        std::thread::sleep(LOOK);
        match keep.try_lock() {
            Ok(k) if *k != kept => return,
            Ok(_) | Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Poisoned(_)) => return,
        }
    }
}
