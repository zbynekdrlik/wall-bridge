//! The instants of Arena's last pictures (#33), for a sender that wants to follow Arena's frames.

use serde::Serialize;
use std::collections::VecDeque;
use std::time::Instant;

/// About 4 s of a 30 fps picture.
pub const KEPT: usize = 128;

/// The picture came between `qpc - late_max_us` and `qpc + read_us`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Arrival {
    /// `QueryPerformanceCounter` when the look that found the new picture was asked of the GPU.
    pub qpc: i64,
    /// Since when the look before had been asked, which still found the old picture.
    pub late_max_us: u64,
    /// How long after `qpc` the GPU's answer was read: the GPU looked some time before. It is
    /// read at one of the next looks, so it is never short.
    pub read_us: u64,
    /// No pause before a vblank lay in front of the look, and the answer was not late: the pause
    /// and the looks around it take less than two pauses.
    pub exact: bool,
}

/// One look at the sender's texture: the GPU did it some time between `asked` and `read`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// Counts the times a texture was opened or read afresh; looks of different ones cannot be
    /// compared.
    pub opening: u64,
    pub asked: Instant,
    pub read: Instant,
}

/// Tells when each new picture came from the looks at the sender's texture.
#[derive(Debug, Clone, Copy, Default)]
pub struct Looks {
    last: Option<Look>,
}

impl Looks {
    /// `look` found the same picture as before.
    pub fn same(&mut self, look: Look) {
        self.last = Some(look);
    }

    /// `look`, asked at `qpc`, found another picture. `None` when nothing says that it is a new
    /// one: the first look of an opening.
    pub fn new_picture(&mut self, look: Look, qpc: i64, pause_us: u64) -> Option<Arrival> {
        let before = self.last.replace(look)?;
        if before.opening != look.opening {
            return None;
        }
        let us = |from: Instant, to: Instant| to.duration_since(from).as_micros() as u64;
        let late_max_us = us(before.asked, look.asked);
        let read_us = us(look.asked, look.read);
        Some(Arrival {
            qpc,
            late_max_us,
            read_us,
            exact: late_max_us < pause_us && read_us < 2 * pause_us,
        })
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
