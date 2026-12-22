//! The instants of Arena's last pictures (#33), for a sender that wants to follow Arena's frames.

use serde::Serialize;
use std::collections::VecDeque;

/// About 4 s of a 30 fps picture.
pub const KEPT: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Arrival {
    /// `QueryPerformanceCounter` at the look that found the new picture.
    pub qpc: i64,
    /// How long before `qpc` it can have come at most: the look before that still found the old
    /// picture.
    pub late_max_us: u64,
    /// `late_max_us` is shorter than the engine's pause before the vblank, so the two looks
    /// belong to one polling run.
    pub exact: bool,
}

/// Tells the instant of each new picture from the instants at which the sender's texture was
/// sampled (in ticks).
#[derive(Debug, Clone, Copy, Default)]
pub struct Looks {
    last: Option<i64>,
}

impl Looks {
    /// The texture was sampled at `at` and held the same picture as before.
    pub fn same(&mut self, at: i64) {
        self.last = Some(at);
    }

    /// The sample of `at` holds another picture.
    /// `None` when nothing says that it is
    /// a new one: the first look at a texture.
    pub fn new_picture(&mut self, at: i64, hz: i64, pause_us: u64) -> Option<Arrival> {
        let before = self.last.replace(at)?;
        let late_max_us = ((at - before).max(0) as i128 * 1_000_000 / hz as i128) as u64;
        Some(Arrival {
            qpc: at,
            late_max_us,
            exact: late_max_us < pause_us,
        })
    }

    /// The next sample has nothing to be compared with (the texture was opened or refreshed).
    pub fn forget(&mut self) {
        self.last = None;
    }
}

/// The newest [`KEPT`] arrivals of one sender, oldest first.
#[derive(Debug, Clone, Default)]
pub struct ArrivalLog {
    sender: String,
    arrivals: VecDeque<Arrival>,
}

impl ArrivalLog {
    pub fn push(&mut self, sender: &str, a: Arrival) {
        if self.sender != sender {
            self.sender = sender.to_string();
            self.arrivals.clear();
        }
        if self.arrivals.len() == KEPT {
            self.arrivals.pop_front();
        }
        self.arrivals.push_back(a);
    }

    pub fn sender(&self) -> &str {
        &self.sender
    }

    pub fn arrivals(&self) -> Vec<Arrival> {
        self.arrivals.iter().copied().collect()
    }
}
