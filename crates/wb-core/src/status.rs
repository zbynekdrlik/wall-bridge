//! The `/api/status` body, also read by SongPlayer's wall report and the tray.

use crate::health::{judge, overall, Reason, State};
use crate::pacing::PacingWindow;
use crate::plan::Plan;
use crate::sender::{SenderState, SenderWatch};
use crate::slow_show::SlowShow;
use serde::{Serialize, Serializer};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DisplayState {
    /// The wall is off the Windows desktop.
    pub specialized: bool,
    /// The engine holds the Display.Core target and scans out to it.
    pub target_acquired: bool,
    pub width: u32,
    pub height: u32,
    pub hz: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TopologyState {
    /// The Surround layout matches the wall definition.
    pub matches: bool,
    /// Epoch ms of the last restore, if any.
    pub last_restore_ms: Option<u64>,
    /// Failed restores in the current back-off period.
    pub failures: u32,
    /// The keeper stopped trying and needs attention.
    pub gave_up: bool,
}

impl DisplayState {
    fn dark() -> DisplayState {
        DisplayState {
            specialized: false,
            target_acquired: false,
            width: 0,
            height: 0,
            hz: 0.0,
        }
    }
}

/// One output of the running preset (#40).
#[derive(Debug, Clone, PartialEq)]
pub struct OutputStatus {
    /// The display as the preset names it.
    pub monitor: String,
    /// The top-level `display`, `sender` and `pacing` and `/api/windows` describe this output.
    pub lead: bool,
    pub state: State,
    /// Why it cannot show its picture as the preset wants.
    pub error: Option<String>,
    /// No retry can mend `error`. For the supervisor, not on the wire.
    pub hopeless: bool,
    pub display: DisplayState,
    /// `None` = a black output.
    pub sender: Option<SenderState>,
    pub pacing: PacingWindow,
    /// Since when it shows a frozen picture instead of the sender's (Unix ms, #48).
    pub frozen_since_ms: Option<u64>,
}

impl Serialize for OutputStatus {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a> {
            monitor: &'a str,
            lead: bool,
            state: &'static str,
            reasons: &'a [Reason],
            error: &'a Option<String>,
            display: &'a DisplayState,
            sender: &'a Option<SenderState>,
            pacing: &'a PacingWindow,
            frozen_since_ms: Option<u64>,
        }
        Wire {
            monitor: &self.monitor,
            lead: self.lead,
            state: self.state.label(),
            reasons: self.state.reasons(),
            error: &self.error,
            display: &self.display,
            sender: &self.sender,
            pacing: &self.pacing,
            frozen_since_ms: self.frozen_since_ms,
        }
        .serialize(s)
    }
}

/// The preset on the outputs (#40).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PresetState {
    /// Its outputs run, or are being started.
    pub running: String,
    /// It is being tried: if it does not come up, the previous one comes back.
    pub switching: bool,
    /// Why the last wanted preset is not the running one. Also the last of the `warnings`.
    pub error: Option<String>,
    /// What the workers were started with. For `/api/sockets`, not on the wire.
    #[serde(skip)]
    pub plan: Plan,
}

impl PresetState {
    /// The same outputs run on under the name of another preset.
    pub fn rename(&mut self, name: &str) {
        self.running = name.into();
        self.plan.name = name.into();
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub version: String,
    pub state: State,
    pub uptime_s: u64,
    pub display: DisplayState,
    pub topology: TopologyState,
    pub sender: SenderState,
    pub pacing: PacingWindow,
    pub warnings: Vec<String>,
    /// Presents of 8 ms or more, oldest first, each with its own time (#22).
    pub slow_shows: Vec<SlowShow>,
    /// Slow presents recorded since the engine started, overwritten ones included.
    pub slow_shows_total: u64,
    pub preset: PresetState,
    /// Every output of the running preset, in its order.
    pub outputs: Vec<OutputStatus>,
}

/// What an output's worker reports each window.
pub struct WindowReport {
    pub display: DisplayState,
    pub sender: SenderState,
    pub pacing: PacingWindow,
    pub slow_shows: Vec<SlowShow>,
    pub slow_shows_total: u64,
    pub uptime_s: u64,
}

impl Status {
    /// The workers of `plan` are about to start: every output is dark until they report.
    pub fn begin(&mut self, plan: &Plan, switching: bool) {
        self.preset.running = plan.name.clone();
        self.preset.switching = switching;
        self.preset.plan = plan.clone();
        let lead = plan.lead();
        self.outputs = plan
            .outputs
            .iter()
            .enumerate()
            .map(|(i, o)| OutputStatus {
                monitor: o.monitor.clone(),
                lead: i == lead,
                state: State::Failed(vec![Reason::DisplayNotAcquired]),
                error: None,
                hopeless: false,
                display: DisplayState::dark(),
                sender: o
                    .source
                    .as_ref()
                    .map(|s| SenderWatch::new(&s.sender).state(0)),
                pacing: PacingWindow::default(),
                frozen_since_ms: None,
            })
            .collect();
        self.slow_shows.clear();
        self.slow_shows_total = 0;
        self.refresh();
    }

    /// The worker of output `i` got or lost its display; `error` says why it has none. A frozen
    /// picture does not outlive that.
    pub fn set_display(
        &mut self,
        i: usize,
        display: DisplayState,
        error: Option<String>,
        uptime_s: u64,
    ) {
        self.outputs[i].display = display;
        self.outputs[i].error = error;
        self.outputs[i].hopeless = false;
        self.outputs[i].frozen_since_ms = None;
        self.uptime_s = uptime_s;
        self.refresh();
    }

    /// No retry can mend the error that output `i` has now.
    pub fn set_hopeless(&mut self, i: usize) {
        self.outputs[i].hopeless = true;
    }

    /// The window of output `i`. `specialized` stays the keeper's: it reads the live targets.
    pub fn set_window(&mut self, i: usize, r: WindowReport) {
        let o = &mut self.outputs[i];
        o.display = DisplayState {
            specialized: o.display.specialized,
            ..r.display
        };
        o.sender = o.sender.is_some().then_some(r.sender);
        o.pacing = r.pacing;
        if o.lead {
            self.slow_shows = r.slow_shows;
            self.slow_shows_total = r.slow_shows_total;
        }
        self.uptime_s = r.uptime_s;
        self.refresh();
    }

    /// The keeper's read of the live targets. The states follow with the next window.
    pub fn set_specialized(&mut self, targets: &[String]) {
        for o in &mut self.outputs {
            o.display.specialized = specialized_from_targets(targets, &o.monitor);
            if o.lead {
                self.display.specialized = o.display.specialized;
            }
        }
    }

    /// The top-level fields from the lead output, and every state.
    fn refresh(&mut self) {
        let mut lead = State::Ok;
        for o in &mut self.outputs {
            o.state = judge(&o.display, None, o.sender.as_ref(), &o.pacing);
            if o.lead {
                self.display = o.display.clone();
                self.sender = match &o.sender {
                    Some(s) => s.clone(),
                    None => SenderWatch::new("").state(0),
                };
                self.pacing = o.pacing.clone();
                lead = judge(
                    &o.display,
                    Some(&self.topology),
                    o.sender.as_ref(),
                    &o.pacing,
                );
            }
        }
        let others = self.outputs.iter().enumerate().filter(|(_, o)| !o.lead);
        self.state = overall(lead, others.map(|(i, o)| (i + 1, &o.state)));
    }
}

impl Serialize for Status {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a> {
            version: &'a str,
            state: &'static str,
            reasons: &'a [Reason],
            uptime_s: u64,
            display: &'a DisplayState,
            topology: &'a TopologyState,
            sender: &'a SenderState,
            pacing: &'a PacingWindow,
            warnings: Vec<&'a String>,
            slow_shows: &'a [SlowShow],
            slow_shows_total: u64,
            preset: &'a PresetState,
            outputs: &'a [OutputStatus],
        }
        Wire {
            version: &self.version,
            state: self.state.label(),
            reasons: self.state.reasons(),
            uptime_s: self.uptime_s,
            display: &self.display,
            topology: &self.topology,
            sender: &self.sender,
            pacing: &self.pacing,
            warnings: self.warnings.iter().chain(&self.preset.error).collect(),
            slow_shows: &self.slow_shows,
            slow_shows_total: self.slow_shows_total,
            preset: &self.preset,
            outputs: &self.outputs,
        }
        .serialize(s)
    }
}

/// True when the wall's target (`monitor` substring of its StableMonitorId) is connected and
/// marked special-purpose (`usage=2`, "removed from desktop"). Lines come from
/// `wb_scanout::list_targets`: `"<id> usage=<n> connected=<bool>"`.
pub fn specialized_from_targets(targets: &[String], monitor: &str) -> bool {
    targets.iter().any(|t| {
        let mut parts = t.split_whitespace();
        let id = parts.next().unwrap_or("");
        id.contains(monitor) && t.contains(" usage=2 ") && t.ends_with(" connected=true")
    })
}

/// The wall's target is connected (on the desktop or not).
pub fn wall_target_present(targets: &[String], monitor: &str) -> bool {
    targets.iter().any(|t| {
        let id = t.split_whitespace().next().unwrap_or("");
        id.contains(monitor) && t.ends_with(" connected=true")
    })
}

/// A connected Surround target (`NVS…`) while the wall's own target is absent: the span was
/// formed from generic EDIDs (TVs off), it is not the wall.
pub fn foreign_span(targets: &[String], monitor: &str) -> Option<String> {
    if wall_target_present(targets, monitor) {
        return None;
    }
    targets
        .iter()
        .filter(|t| t.ends_with(" connected=true"))
        .filter_map(|t| t.split_whitespace().next())
        .find(|id| id.starts_with("NVS"))
        .map(str::to_string)
}

/// Whether the display is there and Windows has it on the desktop. A list without it says
/// nothing about it.
pub fn on_desktop(targets: &[String], monitor: &str) -> bool {
    wall_target_present(targets, monitor) && !specialized_from_targets(targets, monitor)
}

/// Whether `id` is of the same make as the wall's own panels: a joined wall takes the EDID make
/// (3 letters of the vendor, 4 digits of the product) of its first panel.
pub fn same_make(id: &str, wall: &str) -> bool {
    match (id.get(..7), wall.get(..7)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// The wall's panels that are off the desktop one by one. NVAPI lists none of them, so they
/// have to go back to the desktop before they can be joined.
pub fn panels_off_desktop(targets: &[String], wall: &str) -> bool {
    !wall_target_present(targets, wall)
        && targets.iter().any(|t| {
            let id = t.split_whitespace().next().unwrap_or("");
            same_make(id, wall) && specialized_from_targets(std::slice::from_ref(t), id)
        })
}
