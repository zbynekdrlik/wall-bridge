//! Surround keeper decisions: does the NVIDIA Mosaic layout match the wall definition, and
//! when must it be restored. The NVAPI calls live in `wb-topology`; this module decides.
//!
//! Restoring goes through 3 separate displays first: re-forming the 1x3 grid works only from
//! that state, never from a collapsed span (SNV history, #1).

/// One NVAPI Mosaic display grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grid {
    pub rows: u32,
    pub cols: u32,
    /// NVAPI display ids, row-major.
    pub ids: Vec<u32>,
    pub width: u32,
    pub height: u32,
    pub freq: u32,
}

/// The wall definition: a 1 x N grid of these displays, in this order, at this per-display mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallDef {
    pub ids: Vec<u32>,
    pub width: u32,
    pub height: u32,
    pub freq: u32,
    /// Displays that stay their own 1x1 grid (the grabber); kept as they are on every set.
    pub keep_single: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Put the wall, or its panels, back on the desktop: NVAPI lists nothing else.
    Desktop,
    /// Set each wall display as its own 1x1 grid.
    Separate,
    /// Set the 1 x N wall grid.
    FormGrid,
    /// Read back and compare with the definition.
    VerifyGrid,
    /// The joined wall is gone.
    VerifyApart,
    /// Make sure the wall is off the desktop again.
    Specialize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeeperAction {
    None,
    Restore(Vec<Step>),
    /// Too many failed restores: stop and show it.
    GiveUp,
}

/// Failed restores counted inside this window decide giving up.
pub const FAIL_WINDOW_MS: u64 = 30 * 60_000;
pub const MAX_FAILS: usize = 3;
/// Mismatching reads in a row needed before acting.
pub const CONFIRM_READS: u32 = 3;

#[derive(Debug, Clone, Default)]
pub struct KeeperHistory {
    pub matches: bool,
    pub read_errors: u32,
    /// Last read showed no wall display at all and no live span: nothing safe to act on.
    pub unknown: bool,
    /// Wall displays NVAPI does not list while others are listed: TVs off or unplugged.
    pub missing: Vec<u32>,
    pub gave_up: bool,
    pub last_restore_ms: Option<u64>,
    mismatches: u32,
    /// Reads in a row with the grid intact but the wall back on the desktop.
    on_desktop: u32,
    /// Reads in a row with the wall whole and off the desktop.
    healthy: u32,
    failed_at: Vec<u64>,
}

impl KeeperHistory {
    /// Another preset runs, one that wants the Surround or one that does not (#40): what was
    /// counted for the previous one starts over.
    pub fn start_over(&mut self) {
        *self = KeeperHistory {
            matches: true,
            last_restore_ms: self.last_restore_ms,
            ..KeeperHistory::default()
        };
    }

    /// Record the outcome of a restore started by [`decide`].
    pub fn restore_finished(&mut self, now_ms: u64, ok: bool) {
        self.last_restore_ms = Some(now_ms);
        if ok {
            self.failed_at.clear();
            self.gave_up = false;
        } else {
            self.failed_at.push(now_ms);
        }
    }

    /// Failed restores inside the window ending at `now_ms`.
    pub fn failures(&self, now_ms: u64) -> usize {
        self.failed_at
            .iter()
            .filter(|&&t| now_ms.saturating_sub(t) < FAIL_WINDOW_MS)
            .count()
    }
}

impl WallDef {
    pub fn matches(&self, grids: &[Grid]) -> bool {
        grids.iter().any(|g| {
            g.rows == 1
                && g.cols as usize == self.ids.len()
                && g.ids == self.ids
                && (g.width, g.height, g.freq) == (self.width, self.height, self.freq)
        })
    }

    fn kept(&self, current: &[Grid]) -> Vec<Grid> {
        current
            .iter()
            .filter(|g| g.ids.len() == 1 && self.keep_single.contains(&g.ids[0]))
            .cloned()
            .collect()
    }

    fn single(&self, id: u32) -> Grid {
        Grid {
            rows: 1,
            cols: 1,
            ids: vec![id],
            width: self.width,
            height: self.height,
            freq: self.freq,
        }
    }

    /// Grids for [`Step::Separate`]: each wall display alone, plus the kept grids as they are.
    pub fn separate_grids(&self, current: &[Grid]) -> Vec<Grid> {
        let mut out: Vec<Grid> = self.ids.iter().map(|&id| self.single(id)).collect();
        out.extend(self.kept(current));
        out
    }

    /// Grids for [`Step::FormGrid`]: the wall grid, plus the kept grids as they are.
    pub fn formed_grids(&self, current: &[Grid]) -> Vec<Grid> {
        let mut out = vec![Grid {
            rows: 1,
            cols: self.ids.len() as u32,
            ids: self.ids.clone(),
            width: self.width,
            height: self.height,
            freq: self.freq,
        }];
        out.extend(self.kept(current));
        out
    }
}

/// The engine scans out to the whole wall and Windows still has it off the desktop.
/// `specialized` must come from the live target list: Windows can put the wall back on the
/// desktop while the engine keeps its target and its vblanks (measured on SNV 30.10.2026).
pub fn span_live(acquired: bool, specialized: bool, size: (u32, u32), want: (u32, u32)) -> bool {
    acquired && specialized && size == want
}

/// NVAPI lists at least one of the wall's own displays (not a collapsed span's id).
fn wall_display_listed(def: &WallDef, grids: &[Grid]) -> bool {
    grids
        .iter()
        .any(|g| g.ids.iter().any(|id| def.ids.contains(id)))
}

/// One keeper check. A read error never triggers an action and breaks a confirmation run.
///
/// `span_live`: the engine scans out to the wall's specialized Display.Core target at the wall
/// size. NVAPI does not list the Mosaic grid of a span that is removed from the desktop
/// (measured on SNV 30.10.2026), so a live span counts as matching.
///
/// `specialized`: the wall's Display.Core target is marked special-purpose. A grid that NVAPI
/// lists intact while the span is neither live nor specialized is back on the desktop: only
/// [`Step::Specialize`] is needed.
///
/// Some of the wall's displays listed and others not: those TVs are off. Nothing is done and
/// [`KeeperHistory::missing`] names them.
pub fn decide(
    def: &WallDef,
    read: impl FnOnce() -> Result<Vec<Grid>, String>,
    span_live: bool,
    specialized: bool,
    h: &mut KeeperHistory,
    now_ms: u64,
) -> KeeperAction {
    let grids = match read() {
        Ok(g) => g,
        Err(_) => {
            h.read_errors += 1;
            h.mismatches = 0;
            h.on_desktop = 0;
            if span_live {
                h.missing.clear();
                h.unknown = false;
                // NVAPI cannot read Mosaic while the whole wall is specialized and scanned out
                // (EnumDisplayGrids(count) = -130, SNV 12.-13.11.2026); the live span at the
                // wall size is the whole wall, so it matches and counts as a healthy read.
                h.matches = true;
                h.healthy += 1;
                if h.healthy >= CONFIRM_READS {
                    h.failed_at.clear();
                    h.gave_up = false;
                }
            } else {
                h.healthy = 0;
            }
            return KeeperAction::None;
        }
    };
    h.read_errors = 0;
    // Any read that is not whole and off the desktop breaks the healthy run.
    let healthy_before = std::mem::take(&mut h.healthy);
    h.matches = span_live || def.matches(&grids);
    let wall_visible = grids
        .iter()
        .any(|g| g.ids.iter().any(|id| !def.keep_single.contains(id)));
    h.unknown = !h.matches && !wall_visible;
    let listed = |id: &u32| grids.iter().any(|g| g.ids.contains(id));
    h.missing = if h.matches || !wall_display_listed(def, &grids) {
        Vec::new()
    } else {
        def.ids.iter().filter(|id| !listed(id)).copied().collect()
    };
    if !h.missing.is_empty() {
        // Some wall TVs are off: a restore would dissolve the wall and fail to re-form it
        // (SNV 30.10.2026). Report and wait for them.
        h.mismatches = 0;
        h.on_desktop = 0;
        return KeeperAction::None;
    }
    if h.unknown {
        // Re-forming blind could take displays from Arena: report, do not act.
        h.mismatches = 0;
        return KeeperAction::None;
    }
    if h.matches {
        h.mismatches = 0;
        if span_live || specialized {
            h.on_desktop = 0;
            // The wall is whole and off the desktop. A restore that reported an error but
            // formed it anyway (FormGrid -191 when the TVs came on, SNV 6.11.) is not a
            // failure that should count toward giving up. A single good read between
            // collapses is not enough: the wall must stay healthy for CONFIRM_READS reads.
            h.healthy = healthy_before + 1;
            if h.healthy >= CONFIRM_READS {
                h.failed_at.clear();
                h.gave_up = false;
            }
            return KeeperAction::None;
        }
        h.on_desktop += 1;
        if h.on_desktop < CONFIRM_READS {
            return KeeperAction::None;
        }
        h.on_desktop = 0;
        return KeeperAction::Restore(vec![Step::Specialize]);
    }
    h.on_desktop = 0;
    h.mismatches += 1;
    if h.mismatches < CONFIRM_READS {
        return KeeperAction::None;
    }
    h.mismatches = 0;
    let steps = [
        Step::Separate,
        Step::FormGrid,
        Step::VerifyGrid,
        Step::Specialize,
    ];
    change(&steps, h, now_ms)
}

/// The wall's panels are off the desktop one by one while the preset wants them joined. The
/// next read lists them, and one that finds them all separate is enough to join them.
pub fn list_panels(h: &mut KeeperHistory, now_ms: u64) -> KeeperAction {
    let action = change(&[Step::Desktop], h, now_ms);
    h.mismatches = CONFIRM_READS;
    action
}

/// The wall is joined while the preset wants separate displays.
pub fn part(h: &mut KeeperHistory, now_ms: u64) -> KeeperAction {
    change(
        &[Step::Desktop, Step::Separate, Step::VerifyApart],
        h,
        now_ms,
    )
}

fn change(steps: &[Step], h: &mut KeeperHistory, now_ms: u64) -> KeeperAction {
    h.gave_up = h.failures(now_ms) >= MAX_FAILS;
    if h.gave_up {
        KeeperAction::GiveUp
    } else {
        KeeperAction::Restore(steps.to_vec())
    }
}
