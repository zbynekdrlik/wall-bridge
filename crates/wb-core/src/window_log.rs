//! The engine's last hour of reporting windows, read on `GET /api/windows` (#36).
//!
//! songplayer's wall gate counted Arena's uneven pictures with its own SpoutGL readers of
//! "Arena - Screen 2". Their 0.3 ms polls made Arena's cadence on the wall about 3x more
//! uneven and tripled the SpoutAccessMutex contention (#33, A/B 18.12.2026). The engine
//! already counts every Arena picture and how many vblanks it stayed on the wall, so the gate
//! reads these windows instead of reading the sender itself.

use crate::pacing::PacingWindow;
use serde::Serialize;
use std::collections::VecDeque;

/// Windows kept: one hour of 10 s windows.
pub const WINDOW_LOG_LEN: usize = 360;

/// One reporting window with its wall-clock span.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WindowRecord {
    /// Unix ms when the window started.
    pub start_ms: u64,
    /// Unix ms when it ended (the time of its window log line).
    pub end_ms: u64,
    #[serde(flatten)]
    pub pacing: PacingWindow,
    /// Waits for Arena's SpoutAccessMutex that timed out.
    pub lock_timeouts: u64,
    /// Slowest present of the window, µs.
    pub show_us_max: u64,
}

/// The wall-clock span of the current window. Each window starts where the previous one
/// ended and lasts 1 ms or more, so a reader that pages with `since_ms = <last end_ms>` never
/// skips or doubles one, whatever the lock waits or clock steps in between (#36 review).
#[derive(Debug, Clone, Copy)]
pub struct WindowSpan {
    start_ms: u64,
}

impl WindowSpan {
    /// The first window starts at `start_ms` (Unix ms).
    pub fn new(start_ms: u64) -> WindowSpan {
        WindowSpan { start_ms }
    }

    /// Starts the next window at `now_ms` after a pause that is no window (a re-acquire of the
    /// wall), but never before the last window's end, even when the clock stepped back.
    pub fn restart(&mut self, now_ms: u64) {
        self.start_ms = self.start_ms.max(now_ms);
    }

    /// Ends the current window at `now_ms` and starts the next one there; returns the ended
    /// window's (start, end). A clock stepped back ends it 1 ms after it started, never earlier.
    pub fn close(&mut self, now_ms: u64) -> (u64, u64) {
        let start = self.start_ms;
        let end = now_ms.max(start + 1);
        self.start_ms = end;
        (start, end)
    }
}

/// The newest windows, oldest first. A push beyond the capacity drops the oldest.
#[derive(Debug, Clone)]
pub struct WindowLog {
    cap: usize,
    items: VecDeque<WindowRecord>,
}

impl WindowLog {
    /// Keeps at most `cap` windows (at least one).
    pub fn new(cap: usize) -> WindowLog {
        let cap = cap.max(1);
        WindowLog {
            cap,
            items: VecDeque::with_capacity(cap),
        }
    }

    pub fn push(&mut self, record: WindowRecord) {
        if self.items.len() == self.cap {
            self.items.pop_front();
        }
        self.items.push_back(record);
    }

    /// The kept windows that started at or after `since_ms`, oldest first.
    pub fn since(&self, since_ms: u64) -> Vec<WindowRecord> {
        self.items
            .iter()
            .filter(|r| r.start_ms >= since_ms)
            .cloned()
            .collect()
    }
}
