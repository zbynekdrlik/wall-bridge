//! The instants of Arena's last pictures (#33), for a sender that wants to follow Arena's frames.

use serde::Serialize;
use std::collections::VecDeque;

/// About 4 s of a 30 fps picture.
pub const KEPT: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Arrival {
    /// `QueryPerformanceCounter` when the new picture was seen.
    pub qpc: i64,
    /// An earlier look in the same refresh still found the old picture, so it came within one
    /// polling step before `qpc`. Otherwise it came some time since the last refresh's looks
    /// ended, up to a few ms earlier.
    pub exact: bool,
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
