//! Where a missed wall vblank came from (#38). The engine records each slow Spout poll and
//! each miss on the vblank path into preallocated buffers; they are formatted only in the
//! 10 s window line.
use crate::timefmt::hms_utc;

/// A `Reader::poll` call this slow or slower is recorded with its steps.
pub const SLOW_POLL_US: u64 = 4_000;

/// What one `Reader::poll` call spent its time on, in µs. 0 = the step did not run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PollSteps {
    /// Waits for Arena's mutex (before the probe-box copies and before a picture copy).
    pub lock_us: u64,
    /// Queueing the probe-box copies.
    pub boxes_us: u64,
    /// The `Flush` after the probe-box copies.
    pub boxes_flush_us: u64,
    /// The `Map` of the probe readback (it never waits for the GPU).
    pub map_us: u64,
    /// Queueing the copy of a new picture.
    pub copy_us: u64,
    /// The `Flush` after a new picture's copy.
    pub copy_flush_us: u64,
}

/// One poll that took `SLOW_POLL_US` or more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlowPoll {
    /// Unix ms when the poll began.
    pub at_ms: u64,
    /// µs from the vblank wake to the poll's start.
    pub offset_us: u64,
    pub total_us: u64,
    /// "new", "same", "busy", "lock_timeout" or "error".
    pub outcome: &'static str,
    pub steps: PollSteps,
}

impl SlowPoll {
    /// `<UTC start>/+<offset µs>/<total µs>/<outcome>/l<lock>,b<boxes>,bf<flush>,m<map>,c<copy>,cf<flush>`.
    pub fn label(&self) -> String {
        let s = &self.steps;
        format!(
            "{}/+{}/{}/{}/l{},b{},bf{},m{},c{},cf{}",
            hms_utc(self.at_ms),
            self.offset_us,
            self.total_us,
            self.outcome,
            s.lock_us,
            s.boxes_us,
            s.boxes_flush_us,
            s.map_us,
            s.copy_us,
            s.copy_flush_us
        )
    }
}

/// The 10 s window report, timed: it runs after the vblank loop, before the next wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportTime {
    pub total_us: u64,
    /// Of that, the wait for the status write lock (the API and keeper threads read it).
    pub status_lock_us: u64,
}

/// A vblank wake that came one or more refreshes late.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Miss {
    /// Unix ms of the late wake.
    pub at_ms: u64,
    /// Refreshes missed (`missed_between`).
    pub missed: u64,
    /// µs between this wake and the one before.
    pub dt_us: u64,
    /// µs from the wake before to the `WaitForVBlank` call: past one period, the loop ran
    /// late; under it, the wait itself returned a refresh late.
    pub wait_at_us: u64,
    /// The window report that ran between the two wakes, if one did.
    pub report: Option<ReportTime>,
}

impl Miss {
    /// `<UTC wake>/<missed>/dt<µs>/wait_at<µs>/report<µs>,lock<µs>` (`report-` when none ran).
    pub fn label(&self) -> String {
        let report = match self.report {
            Some(r) => format!("report{},lock{}", r.total_us, r.status_lock_us),
            None => "report-".to_string(),
        };
        format!(
            "{}/{}/dt{}/wait_at{}/{report}",
            hms_utc(self.at_ms),
            self.missed,
            self.dt_us,
            self.wait_at_us
        )
    }
}

/// Labels joined with "," (the window line's list format).
pub fn join_labels<T>(items: &[T], label: impl Fn(&T) -> String) -> String {
    items.iter().map(label).collect::<Vec<_>>().join(",")
}
