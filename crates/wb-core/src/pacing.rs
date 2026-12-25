//! Vblank pacing, extracted from the MVP engine loop.
//!
//! Each new picture is shown at a fixed delay (2 vblanks) after the vblank interval it was
//! written in. The interval is decided against the arrival phase's running circular mean, so a
//! picture written near a vblank is never split between two intervals (no 1/3 runs).
//!
//! Arena is often late by more than half a refresh while it receives network pictures (#55), and
//! there one picture alone cannot tell its interval. So as long as the pictures come in a steady
//! beat (30 fps: every 2nd vblank), each is shown one beat after the last one, if it is there in
//! time. A line of expected arrivals tells when the source itself has moved. At 60 fps there is no
//! room to catch up after a late picture, so there each one is judged alone.

use serde::Serialize;

/// Vblanks between a picture's interval and the vblank it is shown at.
const SHOW_DELAY_VB: u64 = 2;
/// Weight of a new arrival in the circular mean of the arrival phase.
const PHASE_ALPHA: f64 = 0.03;
/// Weight of a new inter-arrival interval in its running mean.
const INTERVAL_ALPHA: f64 = 0.05;
/// The mean interval is a beat when it is this close to a whole number of vblanks.
const BEAT_TOLERANCE: f64 = 0.15;
/// This many pictures with such a mean make it one; a pause starts the count again.
const BEAT_PICTURES: u32 = 10;
/// So many pictures after a moved one may still wait for their turn. Then one is dropped, or a
/// source at 60 fps would stay late for good.
const MOVED_PICTURES: u32 = 3;
/// Weight of an arrival's distance from the line of expected arrivals in moving that line.
const LINE_ALPHA: f64 = 0.05;
/// An arrival this far off the line says nothing about it, unless the next one is off too.
const LINE_OFF_VB: f64 = 0.7;
/// An arrival this far off is a new start at once: a pause, or a scene that began.
const LINE_LOST_VB: f64 = 1.5;
/// From the line to the middle of the vblanks a picture may be shown at.
const LINE_DELAY_VB: f64 = SHOW_DELAY_VB as f64 - 0.5;
/// The beat moves to the line's own vblank when it is further from it than this.
const BEAT_SLACK_VB: f64 = 0.9;
/// A picture has to be there this long before the vblank it is shown at (3.3 ms), for the copy.
const COPY_VB: f64 = 0.2;
/// Arrival histogram size; runs of 9 or more vblanks share the last bucket.
const RUN_BUCKETS: usize = 9;
/// A run this long (vblanks) is a hold worth logging on its own, with its time (#15).
pub const LONG_HOLD_VB: u64 = RUN_BUCKETS as u64;

/// What the engine puts on the wall at a vblank.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    /// A new picture from this ring slot.
    New(usize),
    /// Keep the picture already on the wall (`None` before the first one).
    Repeat(Option<usize>),
}

/// Counters for one reporting window (the MVP's 10 s `window` line).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PacingWindow {
    pub vblanks: u64,
    pub new: u64,
    pub repeats: u64,
    pub drops: u64,
    /// `runs[k]` = pictures that stayed on the wall for k + 1 vblanks.
    pub runs: [u64; RUN_BUCKETS],
    /// Running mean of the inter-arrival interval, in vblanks.
    pub interval_vb: f64,
    /// Circular mean of the arrival phase in [0, 1).
    pub phase_mean: f64,
    /// Pictures waiting to be shown.
    pub queue: usize,
    /// Refreshes the display skipped (filled in by the engine from the scanout).
    pub missed_vblanks: u64,
    /// Arrival time after the vblank, p50 / p90 in ms (filled in by the engine).
    pub arrival_ms_p50: f64,
    pub arrival_ms_p90: f64,
}

/// The beat of the source, as of its last picture.
#[derive(Debug, Clone, Copy)]
struct Beat {
    /// When the last picture was expected (vblanks).
    line: f64,
    /// The vblank it is shown at.
    shown_at: u64,
    /// The pictures after it that may still be moved behind it.
    moved: u32,
    /// It was further off the line than [`LINE_OFF_VB`].
    off: bool,
    /// Pictures so far with the mean interval on a whole number.
    pictures: u32,
}

pub struct Pacer {
    ring_len: usize,
    vb_index: u64,
    /// (ring slot, vblank to show it at), oldest first.
    queue: std::collections::VecDeque<(usize, u64)>,
    shown: Option<usize>,
    phase_c: f64,
    phase_s: f64,
    interval_vb: f64,
    last_arrival_vb: Option<f64>,
    beat: Option<Beat>,
    run: u64,
    /// Length of a run >= LONG_HOLD_VB closed at the last `on_vblank`, until taken.
    long_hold: Option<u64>,
    win: PacingWindow,
}

impl Pacer {
    pub fn new(ring_len: usize) -> Pacer {
        assert!(ring_len >= 2, "the ring needs a shown slot and a free slot");
        Pacer {
            ring_len,
            vb_index: 0,
            queue: Default::default(),
            shown: None,
            phase_c: 1.0,
            phase_s: 0.0,
            interval_vb: 2.0,
            last_arrival_vb: None,
            beat: None,
            run: 0,
            long_hold: None,
            win: PacingWindow::default(),
        }
    }

    /// Index of the last vblank passed to [`Pacer::on_vblank`].
    pub fn vb_index(&self) -> u64 {
        self.vb_index
    }

    /// The length (vblanks) of a hold of LONG_HOLD_VB or more that the last `on_vblank` ended
    /// with a new picture; `None` otherwise or once taken.
    pub fn take_long_hold(&mut self) -> Option<u64> {
        self.long_hold.take()
    }

    /// Call right after each vblank. Returns what to put on the wall for the next refresh.
    pub fn on_vblank(&mut self) -> Show {
        self.long_hold = None;
        self.vb_index += 1;
        self.win.vblanks += 1;
        let mut take = None;
        while let Some(&(slot, at)) = self.queue.front() {
            if at > self.vb_index {
                break;
            }
            if take.is_some() {
                self.win.drops += 1;
            }
            take = Some(slot);
            self.queue.pop_front();
        }
        let show = match take {
            Some(slot) => {
                self.shown = Some(slot);
                self.win.new += 1;
                self.close_run();
                Show::New(slot)
            }
            None => {
                self.win.repeats += 1;
                Show::Repeat(self.shown)
            }
        };
        self.run += 1;
        show
    }

    /// A new picture arrived `off_vb` vblank periods after the last vblank.
    /// Returns the ring slot the engine must copy it into; it is queued for display.
    pub fn arrive(&mut self, off_vb: f64) -> usize {
        let slot = match (0..self.ring_len)
            .find(|i| Some(*i) != self.shown && !self.queue.iter().any(|q| q.0 == *i))
        {
            Some(i) => i,
            None => {
                self.win.drops += 1;
                self.queue
                    .pop_front()
                    .expect("a full ring has queued slots")
                    .0
            }
        };

        let frac = off_vb.fract();
        let ang = frac * std::f64::consts::TAU;
        self.phase_c = (1.0 - PHASE_ALPHA) * self.phase_c + PHASE_ALPHA * ang.cos();
        self.phase_s = (1.0 - PHASE_ALPHA) * self.phase_s + PHASE_ALPHA * ang.sin();
        let mean = self.phase_mean();
        // Distance of this arrival from the mean, wrapped to [-0.5, 0.5).
        let d = (frac - mean).rem_euclid(1.0);
        let d = if d >= 0.5 { d - 1.0 } else { d };
        // The interval the mean arrival falls in; this arrival belongs to it when close.
        let m = frac - d;
        let belongs = if m < 0.0 {
            self.vb_index.saturating_sub(1)
        } else if m >= 1.0 {
            self.vb_index + 1
        } else {
            self.vb_index
        };
        let now_vb = self.vb_index as f64 + off_vb;
        if let Some(prev) = self.last_arrival_vb {
            let iv = now_vb - prev;
            if iv > 0.5 && iv < 6.0 {
                self.interval_vb = (1.0 - INTERVAL_ALPHA) * self.interval_vb + INTERVAL_ALPHA * iv;
            }
        }
        self.last_arrival_vb = Some(now_vb);
        let at = self.show_at(now_vb, belongs + SHOW_DELAY_VB);
        self.queue.push_back((slot, at));
        slot
    }

    /// The vblank a picture that arrived at `now_vb` is shown at: on the beat when there is one,
    /// else `alone`, what the picture by itself says.
    fn show_at(&mut self, now_vb: f64, alone: u64) -> u64 {
        let by_itself = alone;
        // After a picture the beat has moved, or that one would never be seen.
        let alone = match self.beat {
            Some(last) if last.moved > 0 => alone.max(last.shown_at + 1),
            _ => alone,
        };
        let moved = match self.beat {
            Some(last) if alone != by_itself => last.moved - 1,
            _ => 0,
        };
        let step = self.interval_vb.round();
        let steady = step >= 2.0 && within(self.interval_vb - step, BEAT_TOLERANCE);
        let err = self.beat.map(|last| now_vb - (last.line + step));
        let beat = match (self.beat, err) {
            (Some(last), Some(err)) if steady && within(err, LINE_LOST_VB) => {
                let off = !within(err, LINE_OFF_VB);
                let line = match (off, last.off) {
                    (true, true) => now_vb, // twice in a row: the source has moved
                    (true, false) => now_vb - err,
                    (false, _) => now_vb - err + LINE_ALPHA * err,
                };
                let (shown_at, moved) = if last.pictures < BEAT_PICTURES {
                    (alone, moved)
                } else {
                    let at = on_beat(last.shown_at, step as u64, line, now_vb);
                    (at, if at == by_itself { 0 } else { MOVED_PICTURES })
                };
                Beat {
                    line,
                    shown_at,
                    moved,
                    off: off && !last.off,
                    pictures: last.pictures.saturating_add(1),
                }
            }
            _ => Beat {
                line: now_vb,
                shown_at: alone,
                moved,
                off: false,
                pictures: 0,
            },
        };
        self.beat = Some(beat);
        beat.shown_at
    }

    /// Returns the counters since the last call and starts a new window.
    pub fn window(&mut self) -> PacingWindow {
        let mut w = std::mem::take(&mut self.win);
        w.interval_vb = self.interval_vb;
        w.phase_mean = self.phase_mean();
        w.queue = self.queue.len();
        w
    }

    fn phase_mean(&self) -> f64 {
        self.phase_s
            .atan2(self.phase_c)
            .rem_euclid(std::f64::consts::TAU)
            / std::f64::consts::TAU
    }

    fn close_run(&mut self) {
        // `run` counts the vblanks the previous picture stayed; it is >= 1 here because
        // nothing can be due at the very first vblank (show delay is 2).
        let i = (self.run.clamp(1, RUN_BUCKETS as u64) - 1) as usize;
        self.win.runs[i] += 1;
        if self.run >= LONG_HOLD_VB {
            self.long_hold = Some(self.run);
        }
        self.run = 0;
    }
}

/// The vblank for a picture that arrived at `now_vb`, `step` after the last one's `shown_at`.
fn on_beat(shown_at: u64, step: u64, line: f64, now_vb: f64) -> u64 {
    let ideal = line + LINE_DELAY_VB;
    let next = shown_at + step;
    let at = if within(next as f64 - ideal, BEAT_SLACK_VB) {
        next
    } else {
        ideal.round() as u64
    };
    let earliest = (now_vb + COPY_VB).ceil() as u64;
    // After the last picture, or that one would never be seen.
    at.max(earliest).max(shown_at + 1)
}

fn within(x: f64, limit: f64) -> bool {
    (-limit..=limit).contains(&x)
}
