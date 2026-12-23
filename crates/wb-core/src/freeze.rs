//! The last picture stays on an output from an Arena crash until the new Arena plays, then it
//! fades to the live one (#48). One [`Freeze`] for each output; it has no clock of its own.
//!
//! A sender is held at every loss, because a crash is known only later. When the sender is back,
//! the scene watch's [`Word`] decides: no crash shows the live picture at once, a crash waits
//! until the scene is connected again and the picture is not black.

use crate::scene::{ArenaId, Decision, Why, DECIDE_WITHIN_MS};
use crate::spout_wire::Content;

/// The change from the frozen to the live picture.
pub const FADE_S: f64 = 1.0;

/// A sender plays once its picture has not been black for this long. Time and not a number of
/// pictures: a scene that stands still gives only one new picture.
pub const PLAYS_AFTER_MS: u64 = 100;

/// How the running Arena started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Not judged yet, or its scene is being connected.
    Pending,
    NoCrash,
    /// After a crash; the scene is connected again, or nothing will be connected.
    AfterCrash,
}

impl Start {
    /// `Reconnect` counts once the clips are connected.
    pub fn of(d: Decision) -> Start {
        match d {
            Decision::Wait => Start::Pending,
            Decision::Nothing(Why::NormalStart | Why::QuitCrash | Why::TooLate) => Start::NoCrash,
            Decision::Nothing(_) | Decision::Reconnect => Start::AfterCrash,
        }
    }
}

/// What one look of the scene watch says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word {
    /// When the look began (Unix ms).
    pub looked_ms: u64,
    /// The running Arena.
    pub arena: Option<ArenaId>,
    pub start: Start,
}

/// Why the frozen picture gives way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The Arena that was there before runs on; only its output was switched.
    SameArena,
    NoCrash,
    /// The new Arena plays after a crash.
    Plays,
    /// It plays, and nobody says how Arena started.
    PlaysUnjudged,
}

impl End {
    pub fn fades(self) -> bool {
        matches!(self, End::Plays | End::PlaysUnjudged)
    }
}

/// What becomes the frozen picture, to be copied at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// The picture that the pacer handed out last.
    Live,
    /// The blend that is shown.
    Blend,
}

/// What is presented at a refresh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// The pacer's new picture, if there is one.
    Normal,
    /// Nothing new: the frozen picture stays.
    Hold,
    /// The frozen and the live picture mixed; the share of the live one.
    Blend(f32),
    /// The pacer's last picture, also when it is not new.
    Restore,
}

/// What an output shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    Live,
    Frozen,
    Blend,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Live,
    /// Since when (Unix ms).
    Held(u64),
    Fade {
        since_ms: u64,
        step: u32,
    },
    /// Live again, at the next refresh.
    Released,
    /// Live again, but no picture has come yet: the frozen one is still shown.
    Awaiting,
}

pub struct Freeze {
    state: State,
    /// Refreshes of a whole fade.
    steps: u32,
    /// The texture opened last.
    handle: Option<u32>,
    /// When it was opened (Unix ms); `None` = the sender is gone.
    opened_ms: Option<u64>,
    /// The Arena, or none, that ran while the shown picture was live; `None` = not known yet.
    from: Option<Option<ArenaId>>,
    /// Since when no picture was black (Unix ms).
    bright_ms: Option<u64>,
    /// A picture came since the sender was opened.
    arrived: bool,
    /// The pacer handed out one of those.
    fresh: bool,
}

impl Freeze {
    /// `open` = the texture that is open already, for an output whose display was opened again.
    pub fn new(hz: f64, open: Option<u32>, now_ms: u64) -> Freeze {
        Freeze {
            state: State::Live,
            steps: ((hz * FADE_S).round() as u32).max(1),
            handle: open,
            opened_ms: open.map(|_| now_ms),
            from: None,
            bright_ms: None,
            arrived: false,
            fresh: false,
        }
    }

    /// The sender is gone; may be called at every check. `shown` = the output has shown a picture.
    #[must_use]
    pub fn lost(&mut self, now_ms: u64, shown: bool) -> Option<Keep> {
        self.opened_ms.take()?;
        self.bright_ms = None;
        self.arrived = false;
        self.fresh = false;
        match self.state {
            State::Live | State::Released if shown => {
                self.state = State::Held(now_ms);
                Some(Keep::Live)
            }
            State::Fade { since_ms, step } => {
                self.state = State::Held(since_ms);
                (step > 0).then_some(Keep::Blend)
            }
            State::Awaiting => {
                self.state = State::Held(now_ms);
                None
            }
            State::Live | State::Released | State::Held(_) => None,
        }
    }

    /// The sender's texture was opened. Another one than before, without a loss in between, is a
    /// loss too: Arena's mapping can outlive it. The same one again follows a failed probe.
    #[must_use]
    pub fn opened(&mut self, handle: u32, now_ms: u64, shown: bool) -> Option<Keep> {
        if self.opened_ms.is_some() && self.handle == Some(handle) {
            return None;
        }
        let keep = self.lost(now_ms, shown);
        self.handle = Some(handle);
        self.opened_ms = Some(now_ms);
        if !matches!(self.state, State::Held(_)) {
            self.from = None;
        }
        keep
    }

    /// A new picture came from the sender.
    pub fn picture(&mut self, content: Content, now_ms: u64) {
        self.arrived = true;
        self.bright_ms = match content {
            Content::Black => None,
            _ => self.bright_ms.or(Some(now_ms)),
        };
    }

    /// The texture that plays, for the other outputs of the same sender: a slice can be black on
    /// purpose. The handle tells the senders apart, and a new Arena from the one before.
    pub fn playing(&self, now_ms: u64) -> Option<u32> {
        let since = self.bright_ms?;
        self.open()
            .filter(|_| now_ms.saturating_sub(since) >= PLAYS_AFTER_MS)
    }

    /// The open texture.
    pub fn open(&self) -> Option<u32> {
        self.handle.filter(|_| self.opened_ms.is_some())
    }

    /// One check. `watched` = a scene watch runs; `plays` = the open texture plays on some output.
    /// Returns why the frozen picture gives way, once.
    pub fn check(
        &mut self,
        now_ms: u64,
        word: Option<Word>,
        watched: bool,
        plays: bool,
    ) -> Option<End> {
        let opened_ms = self.opened_ms?;
        // An older look may have seen the Arena before.
        let word = word.filter(|w| w.looked_ms > opened_ms);
        if !matches!(self.state, State::Held(_)) {
            if self.from.is_none() {
                self.from = word.map(|w| w.arena);
            }
            return None;
        }
        let end = match word {
            Some(w) if self.from == Some(w.arena) => End::SameArena,
            Some(w) if w.arena.is_some() && w.start == Start::NoCrash => End::NoCrash,
            Some(w) if w.arena.is_some() && w.start == Start::AfterCrash => End::Plays,
            _ if !watched || now_ms.saturating_sub(opened_ms) >= DECIDE_WITHIN_MS => {
                End::PlaysUnjudged
            }
            _ => return None,
        };
        if !end.fades() {
            self.release();
        } else if let (State::Held(since_ms), true, true) = (self.state, plays, self.fresh) {
            self.state = State::Fade { since_ms, step: 0 };
        } else {
            return None;
        }
        self.from = word.map(|w| w.arena);
        Some(end)
    }

    /// A person wants the live picture now, whatever it is. `false` = it is on already.
    pub fn show_live(&mut self) -> bool {
        let frozen = self.since_ms().is_some();
        if frozen {
            self.release();
            // The next look names the Arena of the picture that is shown now.
            self.from = None;
        }
        frozen
    }

    fn release(&mut self) {
        self.state = if self.fresh {
            State::Released
        } else {
            State::Awaiting
        };
    }

    /// One refresh; `new` = the pacer handed out a new picture.
    pub fn on_vblank(&mut self, new: bool) -> Step {
        self.fresh |= new && self.arrived;
        match &mut self.state {
            State::Live => Step::Normal,
            State::Held(_) => Step::Hold,
            State::Awaiting => {
                if new {
                    self.state = State::Live;
                }
                Step::Normal
            }
            State::Released => {
                self.state = State::Live;
                Step::Restore
            }
            State::Fade { step, .. } => {
                *step += 1;
                if *step < self.steps {
                    return Step::Blend(*step as f32 / self.steps as f32);
                }
                self.state = State::Live;
                Step::Restore
            }
        }
    }

    /// What to present when the output was covered by something else (the numbers of #40).
    pub fn shows(&self) -> Shows {
        match self.state {
            State::Live | State::Released => Shows::Live,
            State::Held(_) | State::Awaiting | State::Fade { step: 0, .. } => Shows::Frozen,
            State::Fade { .. } => Shows::Blend,
        }
    }

    /// Since when the output does not show the live picture (Unix ms); `None` = it does.
    pub fn since_ms(&self) -> Option<u64> {
        match self.state {
            State::Held(since_ms) | State::Fade { since_ms, .. } => Some(since_ms),
            State::Live | State::Released | State::Awaiting => None,
        }
    }
}
