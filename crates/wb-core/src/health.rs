//! Overall health from the parts of the status.

use crate::pacing::PacingWindow;
use crate::sender::SenderState;
use crate::status::{DisplayState, TopologyState};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    DisplayNotAcquired,
    /// The engine holds its target, but Windows shows the desktop on the wall.
    DisplayOnDesktop,
    TopologyGaveUp,
    TopologyMismatch,
    SenderLost,
    MissedVblanks(u64),
    /// Another output of the preset (1 = the first one) shows no picture of the bridge (#40).
    OutputFailed(usize),
    /// Another output of the preset runs, but not everything is right.
    OutputDegraded(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Ok,
    /// The wall still shows something, but not everything is right.
    Degraded(Vec<Reason>),
    /// The wall does not show the bridge picture.
    Failed(Vec<Reason>),
}

impl State {
    pub fn label(&self) -> &'static str {
        match self {
            State::Ok => "ok",
            State::Degraded(_) => "degraded",
            State::Failed(_) => "failed",
        }
    }

    pub fn reasons(&self) -> &[Reason] {
        match self {
            State::Ok => &[],
            State::Degraded(r) | State::Failed(r) => r,
        }
    }
}

pub struct Inputs<'a> {
    pub display: &'a DisplayState,
    pub topology: &'a TopologyState,
    pub sender: &'a SenderState,
    pub pacing: &'a PacingWindow,
}

pub fn evaluate(i: &Inputs) -> State {
    judge(i.display, Some(i.topology), Some(i.sender), i.pacing)
}

/// The health of one output. `topology` is `None` where the Surround is not its concern,
/// `sender` is `None` for a black output.
pub fn judge(
    display: &DisplayState,
    topology: Option<&TopologyState>,
    sender: Option<&SenderState>,
    pacing: &PacingWindow,
) -> State {
    let mut failed = vec![];
    if !display.target_acquired {
        failed.push(Reason::DisplayNotAcquired);
    } else if !display.specialized {
        failed.push(Reason::DisplayOnDesktop);
    }
    if topology.is_some_and(|t| t.gave_up) {
        failed.push(Reason::TopologyGaveUp);
    }
    if !failed.is_empty() {
        return State::Failed(failed);
    }
    let mut degraded = vec![];
    if topology.is_some_and(|t| !t.matches) {
        degraded.push(Reason::TopologyMismatch);
    }
    if sender.is_some_and(|s| !s.connected) {
        degraded.push(Reason::SenderLost);
    }
    if pacing.missed_vblanks > 0 {
        degraded.push(Reason::MissedVblanks(pacing.missed_vblanks));
    }
    if degraded.is_empty() {
        State::Ok
    } else {
        State::Degraded(degraded)
    }
}

/// The state of the whole engine: the lead output's, with the other outputs (their number,
/// their state) that are not right added. While the lead runs, a dark one beside it is
/// "degraded": something is still shown.
pub fn overall<'a>(lead: State, others: impl Iterator<Item = (usize, &'a State)>) -> State {
    let bad: Vec<Reason> = others
        .filter_map(|(n, s)| match s {
            State::Ok => None,
            State::Degraded(_) => Some(Reason::OutputDegraded(n)),
            State::Failed(_) => Some(Reason::OutputFailed(n)),
        })
        .collect();
    if bad.is_empty() {
        return lead;
    }
    match lead {
        State::Ok => State::Degraded(bad),
        State::Degraded(r) => State::Degraded([r, bad].concat()),
        State::Failed(r) => State::Failed([r, bad].concat()),
    }
}
