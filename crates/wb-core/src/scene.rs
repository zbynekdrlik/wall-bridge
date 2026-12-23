//! The scene on Arena, and whether to connect it again after a crash (#39).
//!
//! A scene is a set of connected clips, at most one per layer. [`Tracker`] learns it one small
//! read at a time, because reading the whole composition stops Arena's output for seconds.
//! [`judge`] and [`decide`] say what a new Arena process means: only after a crash, and only
//! while nobody has connected another clip yet, the remembered scene is connected again. Every doubt
//! ends in [`Why`], which connects nothing.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// No decision before the new Arena is this old: the crash copy and SongPlayer's guard need a
/// moment to show what happened.
pub const DECIDE_AFTER_MS: u64 = 10_000;

/// The composition must be loaded this soon after Arena's start.
pub const DECIDE_WITHIN_MS: u64 = 5 * 60_000;

/// A relaunch comes this soon after the crash. A later start is a new day, not a relaunch.
pub const RELAUNCH_WITHIN_MS: u64 = 10 * 60_000;

/// Layers are counted up to here (SNV has 37).
pub const MAX_LAYERS: u32 = 200;

/// Lines Arena writes to its log only while it quits (SNV, 22.12.2026; the typo is Arena's).
/// Its "Save ... settings" lines are no sign of a quit: every save of the composition writes them.
pub const QUIT_LINES: [&str; 3] = ["Clean up renderer", "Clean up UI", "Clean up Compositon"];

/// Arena appends to one log over several runs. A quit line before this one is an earlier run's.
const STARTED_LINE: &str = "Application successfully initialized";

/// One run of Arena. The start time tells two processes with the same pid apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArenaId {
    pub pid: u32,
    pub started_ms: u64,
}

/// How a run of Arena ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ended {
    pub arena: ArenaId,
    pub exit_code: u32,
}

/// One look at the processes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seen {
    pub running: Option<ArenaId>,
    /// The last Arena that was seen running and then ended.
    pub ended: Option<Ended>,
}

/// Windows ends a crashed process with the exception as its exit code, an NTSTATUS error. Arena
/// writes no crash folder for a fail-fast inside the graphics driver (SNV, 22.12.2026, 12:22
/// and 16:07), so there this code is the only sign. A process that somebody ended has
/// 1, or 0xFFFFFFFF from PowerShell and .NET.
fn is_crash_code(code: u32) -> bool {
    /// Ctrl+C, or the console was closed.
    const CONTROL_C_EXIT: u32 = 0xC000_013A;
    code >> 28 == 0xC && code != CONTROL_C_EXIT
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene {
    /// How many layers the composition has, as far as counted.
    pub layers: u32,
    /// The connected clip's id by layer (1-based).
    pub clips: BTreeMap<u32, i64>,
    /// A whole pass over the layers has found no change since the last one.
    pub settled: bool,
}

/// What the engine keeps on disk, so that its own restart loses nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    /// The Arena process the scene was read from.
    pub arena: ArenaId,
    pub scene: Scene,
    /// When that process was seen gone (Unix ms).
    pub gone_ms: Option<u64>,
    /// The exit code of that process.
    #[serde(default)]
    pub exit_code: Option<u32>,
    /// The next Arena process, while its decision is pending.
    pub relaunch: Option<ArenaId>,
    /// Crash copies that were in the archive before this process could crash.
    pub known_crashes: Vec<String>,
    /// SongPlayer's `guard.ends` while this process runs.
    pub guard_ends: Option<u64>,
}

impl Memory {
    /// A new Arena process, nothing read from it yet.
    pub fn new(arena: ArenaId, known_crashes: Vec<String>, guard_ends: Option<u64>) -> Memory {
        Memory {
            arena,
            scene: Scene::default(),
            gone_ms: None,
            exit_code: None,
            relaunch: None,
            known_crashes,
            guard_ends,
        }
    }

    /// Takes a `guard.ends` read while this Arena runs; `true` when the memory changed. A rise
    /// is not taken: it is the guard ending this very process. A drop is a SongPlayer restart.
    pub fn guard_seen(&mut self, ends: u64) -> bool {
        if self.guard_ends.is_some_and(|known| known <= ends) {
            return false;
        }
        self.guard_ends = Some(ends);
        true
    }
}

/// One layer's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerRead {
    Connected(i64),
    Empty,
    /// No usable answer. It never counts as an empty layer.
    Failed,
}

/// The few small requests the scene needs from Arena. `None` and `Err`: no usable answer.
pub trait ArenaApi {
    fn active(&mut self, layer: u32) -> LayerRead;
    fn layer_exists(&mut self, layer: u32) -> Option<bool>;
    fn clip_exists(&mut self, clip: i64) -> Option<bool>;
    fn connect(&mut self, clip: i64) -> Result<(), String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Another clip, or none, is connected on this layer. The scene is no longer settled.
    Changed {
        layer: u32,
        from: Option<i64>,
        to: Option<i64>,
        /// The scene was settled until this change.
        was_settled: bool,
    },
    Settled,
}

/// Reads the scene layer by layer, one request per [`Tracker::step`].
#[derive(Debug, Clone)]
pub struct Tracker {
    scene: Scene,
    next: u32,
    /// This pass saw a change or a failed read, so it settles nothing.
    unclean: bool,
}

impl Tracker {
    pub fn new(scene: Scene) -> Tracker {
        Tracker {
            scene,
            next: 1,
            unclean: false,
        }
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn step(&mut self, api: &mut impl ArenaApi) -> Option<Event> {
        let layer = self.next;
        if layer <= self.scene.layers {
            self.next += 1;
            return self.take(layer, api.active(layer));
        }
        if layer <= MAX_LAYERS {
            match api.layer_exists(layer) {
                Some(true) => {
                    self.scene.layers = layer;
                    return None;
                }
                Some(false) => {}
                None => self.unclean = true,
            }
        }
        self.end_pass()
    }

    fn take(&mut self, layer: u32, read: LayerRead) -> Option<Event> {
        let to = match read {
            LayerRead::Connected(clip) => Some(clip),
            LayerRead::Empty => None,
            LayerRead::Failed => {
                self.unclean = true;
                return None;
            }
        };
        let from = match to {
            Some(clip) => self.scene.clips.insert(layer, clip),
            None => self.scene.clips.remove(&layer),
        };
        if from == to {
            return None;
        }
        self.unclean = true;
        Some(Event::Changed {
            layer,
            from,
            to,
            was_settled: std::mem::take(&mut self.scene.settled),
        })
    }

    fn end_pass(&mut self) -> Option<Event> {
        self.next = 1;
        let clean = !std::mem::take(&mut self.unclean) && self.scene.layers > 0;
        if !clean || self.scene.settled {
            return None;
        }
        self.scene.settled = true;
        Some(Event::Settled)
    }
}

/// The end of Arena's log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogTail {
    pub text: String,
    /// The log's last write (Unix ms).
    pub modified_ms: u64,
}

impl LogTail {
    /// The run that wrote the end of this log was quitting.
    pub fn quitting(&self) -> bool {
        let run = self
            .text
            .rsplit_once(STARTED_LINE)
            .map_or(self.text.as_str(), |(_, run)| run);
        QUIT_LINES.iter().any(|q| run.contains(q))
    }
}

/// A crash in the archive that was not there before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crash {
    pub name: String,
    /// When Arena crashed (Unix ms).
    pub at_ms: u64,
    /// Arena's log copied at the crash.
    pub log: Option<LogTail>,
}

/// What is known about the end of the remembered Arena process.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Evidence {
    /// Crash copies that are not in [`Memory::known_crashes`].
    pub crashes: Vec<Crash>,
    /// SongPlayer's `guard.ends` now.
    pub guard_ends: Option<u64>,
    /// Arena's log as the engine last read it before the relaunch.
    pub log: Option<LogTail>,
}

/// Why nothing is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    NormalStart,
    QuitCrash,
    SeveralCrashes,
    RestartedAgain,
    NoLog,
    UnknownTime,
    TooLate,
    NotSettled,
    NothingPlayed,
    NotLoaded,
    ClipConnected,
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Why::NormalStart => "normal start, no sign of a crash",
            Why::QuitCrash => "Arena was quitting when it crashed",
            Why::SeveralCrashes => "more than one new crash, unclear which one was the scene's",
            Why::RestartedAgain => "Arena started again before the decision",
            Why::NoLog => "no Arena log from before the relaunch, a quit cannot be ruled out",
            Why::UnknownTime => "unknown when Arena ended",
            Why::TooLate => "Arena started too long after the crash",
            Why::NotSettled => "the scene was changing shortly before the crash",
            Why::NothingPlayed => "no clip was connected before the crash",
            Why::NotLoaded => "the remembered clips did not all show up in time",
            Why::ClipConnected => "another clip is already connected",
        })
    }
}

/// Whether the start of `now` is a relaunch after a crash that wants its scene back.
pub fn judge(m: &Memory, now: ArenaId, ev: &Evidence) -> Result<(), Why> {
    if m.relaunch.is_some_and(|r| r != now) {
        return Err(Why::RestartedAgain);
    }
    // A crash from before this process started was copied late.
    let crashes: Vec<&Crash> = ev
        .crashes
        .iter()
        .filter(|c| c.at_ms > m.arena.started_ms)
        .collect();
    let guard_rose = matches!((m.guard_ends, ev.guard_ends), (Some(was), Some(is)) if is > was);
    let died = m.exit_code.is_some_and(is_crash_code);
    let crash = match crashes[..] {
        [] if !guard_rose && !died => return Err(Why::NormalStart),
        [] => None,
        [one] => Some(one),
        _ => return Err(Why::SeveralCrashes),
    };
    // A log written after the new start is the new Arena's and says nothing about the old one.
    let logs: Vec<&LogTail> = [crash.and_then(|c| c.log.as_ref()), ev.log.as_ref()]
        .into_iter()
        .flatten()
        .filter(|l| l.modified_ms < now.started_ms && !l.text.trim().is_empty())
        .collect();
    if logs.is_empty() {
        return Err(Why::NoLog);
    }
    if logs.iter().any(|l| l.quitting()) {
        return Err(Why::QuitCrash);
    }
    let ended_ms = [m.gone_ms, crash.map(|c| c.at_ms)]
        .into_iter()
        .flatten()
        .min()
        .ok_or(Why::UnknownTime)?;
    if now.started_ms.saturating_sub(ended_ms) > RELAUNCH_WITHIN_MS {
        return Err(Why::TooLate);
    }
    if !m.scene.settled {
        return Err(Why::NotSettled);
    }
    if m.scene.clips.is_empty() {
        return Err(Why::NothingPlayed);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Too early, or the composition is not loaded yet: ask again.
    Wait,
    Nothing(Why),
    Reconnect,
}

/// One look at a new Arena process that is `age_ms` old. It asks Arena only when [`judge`]
/// found a crash.
pub fn decide(
    m: &Memory,
    now: ArenaId,
    age_ms: u64,
    ev: &Evidence,
    api: &mut impl ArenaApi,
) -> Decision {
    if age_ms < DECIDE_AFTER_MS {
        return Decision::Wait;
    }
    if let Err(why) = judge(m, now, ev) {
        return Decision::Nothing(why);
    }
    if age_ms > DECIDE_WITHIN_MS {
        return Decision::Nothing(Why::NotLoaded);
    }
    if !m
        .scene
        .clips
        .values()
        .all(|&c| api.clip_exists(c) == Some(true))
    {
        return Decision::Wait;
    }
    for layer in 1..=m.scene.layers {
        match api.active(layer) {
            LayerRead::Empty => {}
            LayerRead::Connected(c) if m.scene.clips.get(&layer) == Some(&c) => {}
            LayerRead::Connected(_) => return Decision::Nothing(Why::ClipConnected),
            LayerRead::Failed => return Decision::Wait,
        }
    }
    Decision::Reconnect
}

/// What [`reconnect`] did, as layers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reconnected {
    pub connected: Vec<u32>,
    pub failed: Vec<(u32, String)>,
    /// Someone else connected a clip here meanwhile; the layers after it were left alone.
    pub stopped_at: Option<u32>,
}

/// Connects the scene, once. Each layer is read again right before its clip; one that already
/// plays it is left as it is.
pub fn reconnect(scene: &Scene, api: &mut impl ArenaApi) -> Reconnected {
    let mut out = Reconnected::default();
    for (&layer, &clip) in &scene.clips {
        match api.active(layer) {
            LayerRead::Connected(c) if c == clip => {}
            LayerRead::Connected(_) => {
                out.stopped_at = Some(layer);
                break;
            }
            LayerRead::Failed => out.failed.push((layer, "layer not readable".into())),
            LayerRead::Empty => match api.connect(clip) {
                Ok(()) => out.connected.push(layer),
                Err(e) => out.failed.push((layer, e)),
            },
        }
    }
    out
}
